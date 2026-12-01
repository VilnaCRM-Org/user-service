<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Application\Factory\IssuedSessionFactoryInterface;
use App\User\Application\Provider\AccountLockoutProviderInterface;
use App\User\Application\Validator\PasskeyCredentialValidatorInterface;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Repository\PasskeyChallengeRepositoryInterface;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Publisher\SignInPublisherInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use RuntimeException;
use Symfony\Component\HttpKernel\Exception\LockedHttpException;

final class PasskeySignInLockoutTest extends UnitTestCase
{
    private UserRepositoryInterface&MockObject $userRepository;
    private PasskeyCredentialRepositoryInterface&MockObject $credentialRepository;
    private PasskeyCredentialValidatorInterface&MockObject $credentialValidator;
    private SignInPublisherInterface&MockObject $signInPublisher;
    private PasskeyChallengeRepositoryInterface&MockObject $challengeRepository;
    private PasskeyCommandHandlerTestObjects $objects;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->objects = new PasskeyCommandHandlerTestObjects($this->faker);
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->credentialRepository = $this->createMock(
            PasskeyCredentialRepositoryInterface::class
        );
        $this->credentialValidator = $this->createMock(PasskeyCredentialValidatorInterface::class);
        $this->signInPublisher = $this->createMock(SignInPublisherInterface::class);
        $this->challengeRepository = $this->createMock(PasskeyChallengeRepositoryInterface::class);
    }

    public function testLockedAccountIsRejectedLikePasswordSignIn(): void
    {
        $lockout = new PasskeyAccountLockoutProviderStub(true);
        $email = strtoupper($this->objects->user('authenticationEmail'));
        $this->givenStoredCredentialOwnedBy($email);
        $this->credentialValidator->expects($this->never())->method('verifyAssertion');
        $this->credentialRepository->expects($this->never())->method('recordUsage');
        $this->expectOnlyLockedOutPublication($email);

        try {
            $this->createSupport($lockout)->complete($this->credentialPayload());
            self::fail('Expected the locked account to be rejected.');
        } catch (LockedHttpException $exception) {
            $this->assertLockedResponse($exception);
        }

        self::assertSame([strtolower($email)], $lockout->checkedEmails());
    }

    public function testUnlockedAccountIsNotReportedAsLockedOut(): void
    {
        $lockout = new PasskeyAccountLockoutProviderStub(false);
        $this->givenStoredCredentialOwnedBy($this->objects->user('authenticationEmail'));
        $this->credentialValidator->expects($this->once())
            ->method('verifyAssertion')
            ->willThrowException(new RuntimeException('Stop after the lockout check.'));
        $this->signInPublisher->expects($this->never())->method('publishLockedOut');

        $this->expectException(RuntimeException::class);

        $this->createSupport($lockout)->complete($this->credentialPayload());
    }

    private function expectOnlyLockedOutPublication(string $email): void
    {
        $this->signInPublisher->expects($this->once())
            ->method('publishLockedOut')
            ->with(
                strtolower($email),
                AccountLockoutProviderInterface::MAX_ATTEMPTS,
                AccountLockoutProviderInterface::LOCKOUT_SECONDS
            );
        $this->signInPublisher->expects($this->never())->method('publishFailed');
        $this->signInPublisher->expects($this->never())->method('publishSignedIn');
    }

    private function assertLockedResponse(LockedHttpException $exception): void
    {
        self::assertSame('Account temporarily locked', $exception->getMessage());
        self::assertSame(
            ['Retry-After' => (string) AccountLockoutProviderInterface::LOCKOUT_SECONDS],
            $exception->getHeaders()
        );
    }

    /**
     * @return array<string, string>
     */
    private function credentialPayload(): array
    {
        return ['id' => $this->objects->credential('rawCredentialId')];
    }

    private function givenStoredCredentialOwnedBy(string $email): void
    {
        $userId = $this->objects->user('authenticationUserId');
        $user = $this->objects->createUser($userId, $email);
        $challenge = $this->objects->createAuthenticationChallenge($userId);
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
            ->willReturn($this->objects->credential('rawCredentialId'));
        $this->credentialRepository->method('findByCredentialId')
            ->willReturn($this->objects->createCredential($userId));
        $this->userRepository->method('findById')->willReturn($user);
    }

    private function createSupport(
        AccountLockoutProviderInterface $lockout
    ): PasskeySignInCommandHandlerTestSupport {
        $support = new PasskeySignInCommandHandlerTestSupport(
            $this->userRepository,
            $this->credentialRepository,
            $this->challengeRepository,
            $this->createMock(IdFactoryInterface::class),
            $this->credentialValidator,
            $this->createMock(IssuedSessionFactoryInterface::class),
            $this->createMock(PendingTwoFactorRepositoryInterface::class),
            $this->signInPublisher,
            $this->objects
        );
        $support->useLockoutProvider($lockout);

        return $support;
    }
}
