<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\DTO\VerifiedPasskeyCredential;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Application\Factory\IssuedSessionFactoryInterface;
use App\User\Application\Validator\PasskeyCredentialValidatorInterface;
use App\User\Domain\Collection\UserCollection;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\PasskeyChallengeRepositoryInterface;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Publisher\SignInPublisherInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use RuntimeException;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;

final class PasskeySignInFailureEventsTest extends UnitTestCase
{
    private UserRepositoryInterface&MockObject $userRepository;
    private PasskeyCredentialRepositoryInterface&MockObject $credentialRepository;
    private PasskeyChallengeRepositoryInterface&MockObject $challengeRepository;
    private PasskeyCredentialValidatorInterface&MockObject $credentialValidator;
    private IssuedSessionFactoryInterface&MockObject $sessionFactory;
    private SignInPublisherInterface&MockObject $signInPublisher;
    private PasskeyCommandHandlerTestObjects $objects;
    private PasskeySignInCommandHandlerTestSupport $support;
    private User $user;
    private PasskeyCredential $storedCredential;
    /** @var array{id: string} */
    private array $payload;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->createMocks();
        $this->support = $this->createSupport();
        $this->user = $this->objects->createUser(
            $this->objects->user('authenticationUserId'),
            $this->objects->user('authenticationEmail')
        );
        $this->storedCredential = $this->objects->createCredential($this->user->getId());
        $this->payload = ['id' => $this->objects->credential('rawCredentialId')];
        $this->expectStoredCredentialAndOwner();
    }

    public function testFailedAssertionPublishesSignInFailedEvent(): void
    {
        $this->credentialValidator->expects($this->once())
            ->method('verifyAssertion')
            ->willThrowException($this->invalidCredentialException());
        $this->credentialRepository->expects($this->never())->method('recordUsage');
        $this->expectFailedEvent();

        $this->assertCompletionRejected();
    }

    public function testConflictingCounterWriteIsRejectedAndPublishesSignInFailedEvent(): void
    {
        $this->expectVerifiedAssertion();
        $this->credentialRepository->expects($this->once())
            ->method('recordUsage')
            ->with($this->storedCredential, $this->objects->credential('credentialRecord'))
            ->willReturn(false);
        $this->sessionFactory->expects($this->never())->method('create');
        $this->signInPublisher->expects($this->never())->method('publishSignedIn');
        $this->expectFailedEvent();

        $this->assertCompletionRejected();
    }

    public function testFailureEventDispatchErrorDoesNotMaskTheAuthenticationFailure(): void
    {
        $this->credentialValidator->expects($this->once())
            ->method('verifyAssertion')
            ->willThrowException($this->invalidCredentialException());
        $this->signInPublisher->expects($this->once())
            ->method('publishFailed')
            ->willThrowException(new RuntimeException('Event bus unavailable.'));

        $this->assertCompletionRejected();
    }

    private function createMocks(): void
    {
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->userRepository->method('findByEmailCaseInsensitive')
            ->willReturn(new UserCollection());
        $this->credentialRepository = $this->createMock(
            PasskeyCredentialRepositoryInterface::class
        );
        $this->challengeRepository = $this->createMock(PasskeyChallengeRepositoryInterface::class);
        $this->credentialValidator = $this->createMock(PasskeyCredentialValidatorInterface::class);
        $this->sessionFactory = $this->createMock(IssuedSessionFactoryInterface::class);
        $this->signInPublisher = $this->createMock(SignInPublisherInterface::class);
        $this->objects = new PasskeyCommandHandlerTestObjects($this->faker);
    }

    private function createSupport(): PasskeySignInCommandHandlerTestSupport
    {
        return new PasskeySignInCommandHandlerTestSupport(
            $this->userRepository,
            $this->credentialRepository,
            $this->challengeRepository,
            $this->createMock(IdFactoryInterface::class),
            $this->credentialValidator,
            $this->sessionFactory,
            $this->createMock(PendingTwoFactorRepositoryInterface::class),
            $this->signInPublisher,
            $this->objects
        );
    }

    private function invalidCredentialException(): UnauthorizedHttpException
    {
        return new UnauthorizedHttpException('Bearer', 'Invalid passkey credential.');
    }

    private function assertCompletionRejected(): void
    {
        try {
            $this->support->complete($this->payload);
            self::fail('Expected the passkey sign-in to be rejected.');
        } catch (UnauthorizedHttpException $exception) {
            self::assertSame('Invalid passkey credential.', $exception->getMessage());
        }
    }

    private function expectFailedEvent(): void
    {
        $this->signInPublisher->expects($this->once())
            ->method('publishFailed')
            ->with(
                $this->user->getEmail(),
                $this->objects->user('ipAddress'),
                $this->objects->user('userAgent'),
                'invalid_passkey'
            );
    }

    private function expectVerifiedAssertion(): void
    {
        $this->credentialValidator->expects($this->once())
            ->method('verifyAssertion')
            ->willReturn(new VerifiedPasskeyCredential(
                $this->storedCredential->getCredentialId(),
                $this->objects->credential('credentialRecord')
            ));
    }

    private function expectStoredCredentialAndOwner(): void
    {
        $challenge = $this->objects->createAuthenticationChallenge($this->user->getId());
        $this->challengeRepository->method('claimActive')->willReturnCallback(
            static function (
                string $id,
                string $purpose,
                DateTimeImmutable $at
            ) use ($challenge): PasskeyChallenge {
                $challenge->consume($at);

                return $challenge;
            }
        );
        $this->credentialValidator->method('extractCredentialId')
            ->willReturn($this->storedCredential->getCredentialId());
        $this->credentialRepository->method('findByCredentialId')
            ->willReturn($this->storedCredential);
        $this->userRepository->method('findById')->willReturn($this->user);
    }
}
