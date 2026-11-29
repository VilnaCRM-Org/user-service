<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Application\Factory\IssuedSessionFactoryInterface;
use App\User\Application\Validator\PasskeyCredentialValidatorInterface;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Repository\PasskeyChallengeRepositoryInterface;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Publisher\SignInPublisherInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;

final class PasskeySignInUnknownCredentialFailureTest extends UnitTestCase
{
    private UserRepositoryInterface&MockObject $userRepository;
    private PasskeyCredentialRepositoryInterface&MockObject $credentialRepository;
    private SignInPublisherInterface&MockObject $signInPublisher;
    private PasskeyCommandHandlerTestObjects $objects;
    private PasskeySignInCommandHandlerTestSupport $support;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->objects = new PasskeyCommandHandlerTestObjects($this->faker);
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->credentialRepository = $this->createMock(
            PasskeyCredentialRepositoryInterface::class
        );
        $this->signInPublisher = $this->createMock(SignInPublisherInterface::class);
    }

    public function testUnknownCredentialIdPublishesSignInFailedEvent(): void
    {
        $userId = $this->faker->uuid();
        $this->givenChallengeFor($userId);
        $this->credentialRepository->method('findByCredentialId')->willReturn(null);
        $this->expectFailedEvent();

        $this->assertCompletionRejected();
    }

    public function testCredentialOfAnotherUserPublishesSignInFailedEvent(): void
    {
        $this->givenChallengeFor($this->faker->uuid());
        $foreign = $this->objects->createCredential($this->faker->uuid());
        $this->credentialRepository->method('findByCredentialId')->willReturn($foreign);
        $this->expectFailedEvent();

        $this->assertCompletionRejected();
    }

    public function testCredentialWithMissingOwnerPublishesSignInFailedEvent(): void
    {
        $userId = $this->faker->uuid();
        $this->givenChallengeFor($userId);
        $this->credentialRepository->method('findByCredentialId')
            ->willReturn($this->objects->createCredential($userId));
        $this->userRepository->method('findById')->willReturn(null);
        $this->expectFailedEvent();

        $this->assertCompletionRejected();
    }

    private function createCredentialValidator(): PasskeyCredentialValidatorInterface
    {
        $validator = $this->createMock(PasskeyCredentialValidatorInterface::class);
        $validator->method('extractCredentialId')
            ->willReturn($this->objects->credential('rawCredentialId'));
        $validator->expects($this->never())->method('verifyAssertion');

        return $validator;
    }

    private function givenChallengeFor(string $userId): void
    {
        $this->support = new PasskeySignInCommandHandlerTestSupport(
            $this->userRepository,
            $this->credentialRepository,
            $this->createChallengeRepositoryFor($userId),
            $this->createMock(IdFactoryInterface::class),
            $this->createCredentialValidator(),
            $this->createMock(IssuedSessionFactoryInterface::class),
            $this->createMock(PendingTwoFactorRepositoryInterface::class),
            $this->signInPublisher,
            $this->objects
        );
    }

    private function createChallengeRepositoryFor(
        string $userId
    ): PasskeyChallengeRepositoryInterface&MockObject {
        $challenge = $this->objects->createAuthenticationChallenge($userId);
        $repository = $this->createMock(PasskeyChallengeRepositoryInterface::class);
        $repository->method('claimActive')->willReturnCallback(
            static function (
                string $id,
                string $purpose,
                DateTimeImmutable $at
            ) use ($challenge): PasskeyChallenge {
                $challenge->consume($at);

                return $challenge;
            }
        );

        return $repository;
    }

    private function expectFailedEvent(): void
    {
        $this->signInPublisher->expects($this->once())
            ->method('publishFailed')
            ->with(
                $this->objects->user('authenticationEmail'),
                $this->objects->user('ipAddress'),
                $this->objects->user('userAgent'),
                'invalid_passkey'
            );
        $this->signInPublisher->expects($this->never())->method('publishSignedIn');
    }

    private function assertCompletionRejected(): void
    {
        try {
            $this->support->complete(['id' => $this->objects->credential('rawCredentialId')]);
            self::fail('Expected the passkey sign-in to be rejected.');
        } catch (UnauthorizedHttpException $exception) {
            self::assertSame('Invalid passkey credential.', $exception->getMessage());
        }
    }
}
