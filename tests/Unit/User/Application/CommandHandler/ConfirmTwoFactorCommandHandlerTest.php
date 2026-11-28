<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Shared\Infrastructure\Factory\UuidFactory as SharedUuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\ConfirmTwoFactorCommand;
use App\User\Application\CommandHandler\ConfirmTwoFactorCommandHandler;
use App\User\Application\DTO\ConfirmTwoFactorCommandResponse;
use App\User\Application\Factory\RecoveryCodeBatchFactoryInterface;
use App\User\Application\Query\FindUserByEmailQueryHandlerInterface;
use App\User\Application\Resolver\AuthenticatedUserResolver;
use App\User\Application\Validator\TwoFactorCodeValidatorInterface;
use App\User\Domain\Entity\RecoveryCode;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\DuplicateEmailException;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Publisher\SessionPublisherInterface;
use App\User\Infrastructure\Publisher\TwoFactorPublisherInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\ConflictHttpException;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;
use Symfony\Component\Uid\Ulid;

final class ConfirmTwoFactorCommandHandlerTest extends UnitTestCase
{
    private UserRepositoryInterface&MockObject $userRepository;
    private FindUserByEmailQueryHandlerInterface&MockObject $findUserByEmailQueryHandler;
    private AuthSessionRepositoryInterface&MockObject $authSessionRepository;
    private TwoFactorCodeValidatorInterface&MockObject $twoFactorCodeVerifier;
    private RecoveryCodeBatchFactoryInterface&MockObject $recoveryCodeBatchFactory;
    private TwoFactorPublisherInterface&MockObject $events;
    private SessionPublisherInterface&MockObject $sessionEvents;
    private UserFactory $userFactory;
    private UuidTransformer $uuidTransformer;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->findUserByEmailQueryHandler =
            $this->createMock(FindUserByEmailQueryHandlerInterface::class);
        $this->authSessionRepository = $this->createMock(AuthSessionRepositoryInterface::class);
        $this->twoFactorCodeVerifier = $this->createMock(TwoFactorCodeValidatorInterface::class);
        $this->recoveryCodeBatchFactory = $this->createMock(
            RecoveryCodeBatchFactoryInterface::class
        );
        $this->events = $this->createMock(TwoFactorPublisherInterface::class);
        $this->sessionEvents = $this->createMock(SessionPublisherInterface::class);
        $this->userFactory = new UserFactory();
        $this->uuidTransformer = new UuidTransformer(new SharedUuidFactory());
    }

    public function testSuccessfulConfirmEnablesTwoFactor(): void
    {
        $user = $this->createUserWithSecret();
        $code = '123456';
        $sessionId = $this->faker->uuid();
        $expectedCodes = $this->createExpectedRecoveryCodes();

        $this->configureUserLookup($user);
        $this->expectTotpVerification($user, $code);
        $this->expectUserSavedWithTwoFactorEnabled();
        $this->expectGeneratedRecoveryCodes($user, $expectedCodes);
        $this->expectBulkSessionRevocation($user, $sessionId, 0);
        $this->events->expects($this->once())->method('publishEnabled');
        $this->sessionEvents->expects($this->once())->method('publishAllSessionsRevoked');

        $response = $this->invokeHandler($user->getEmail(), $code, $sessionId);
        $codes = $response->getRecoveryCodes();
        $this->assertCount(RecoveryCode::COUNT, $codes);
    }

    public function testInvalidCodeThrowsUnauthorized(): void
    {
        $user = $this->createUserWithSecret();
        $this->findUserByEmailQueryHandler->method('find')->willReturn($user);

        $this->twoFactorCodeVerifier->expects($this->once())
            ->method('verifyTotpForSetupOrFail')
            ->with($user, '000000')
            ->willThrowException(
                new UnauthorizedHttpException('Bearer', 'Invalid two-factor code.')
            );

        $this->recoveryCodeBatchFactory->expects($this->never())->method('create');
        $this->expectException(UnauthorizedHttpException::class);
        $this->expectExceptionMessage('Invalid two-factor code.');
        $this->createHandler()->__invoke(new ConfirmTwoFactorCommand(
            $user->getEmail(),
            '000000',
            $this->faker->uuid()
        ));
    }

    public function testUserWithoutSecretThrowsUnauthorized(): void
    {
        $user = $this->createUser($this->faker->email());
        $this->findUserByEmailQueryHandler->method('find')->willReturn($user);
        $this->twoFactorCodeVerifier->expects($this->never())->method('verifyTotpForSetupOrFail');
        $this->expectException(UnauthorizedHttpException::class);
        $this->invokeExpectingUnauthorized($user->getEmail());
    }

    public function testAlreadyEnabledThrowsConflictWithoutSideEffects(): void
    {
        $user = $this->createUserWithSecret();
        $user->enableTwoFactor();
        $this->configureUserLookupStub($user);
        $this->expectNoConfirmSideEffects();

        $this->expectException(ConflictHttpException::class);
        $this->expectExceptionMessage('Two-factor authentication is already enabled.');
        $this->invokeExpectingUnauthorized($user->getEmail());
    }

    public function testUserNotFoundThrowsUnauthorized(): void
    {
        $this->findUserByEmailQueryHandler->method('find')->willReturn(null);

        $this->expectException(UnauthorizedHttpException::class);

        $this->invokeExpectingUnauthorized($this->faker->email());
    }

    public function testDuplicateEmailThrowsUnauthorizedWithoutSideEffects(): void
    {
        $email = $this->faker->email();
        $this->findUserByEmailQueryHandler->method('find')->with($email)
            ->willThrowException(new DuplicateEmailException($email));
        $this->expectNoConfirmSideEffects();

        $this->expectException(UnauthorizedHttpException::class);
        $this->expectExceptionMessage('Authentication required.');
        $this->invokeExpectingUnauthorized($email);
    }

    public function testRevokesOtherSessionsOnSuccess(): void
    {
        $user = $this->createUserWithSecret();

        $this->configureUserLookupStub($user);
        $this->twoFactorCodeVerifier->method('verifyTotpForSetupOrFail');
        $this->expectBulkSessionRevocation($user, 'current-session-id', 1);

        $this->recoveryCodeBatchFactory->method('create')->willReturn([]);
        $this->events->method('publishEnabled');
        $this->sessionEvents->method('publishAllSessionsRevoked');

        $this->invokeHandler($user->getEmail(), '123456', 'current-session-id');
    }

    public function testDoesNotRevokeCurrentSession(): void
    {
        $user = $this->createUserWithSecret();
        $currentSessionId = 'current-session-id';

        $this->configureUserLookupStub($user);
        $this->twoFactorCodeVerifier->method('verifyTotpForSetupOrFail');
        $this->expectBulkSessionRevocation($user, $currentSessionId, 0);

        $this->authSessionRepository->expects($this->never())->method('save');
        $this->recoveryCodeBatchFactory->method('create')->willReturn([]);
        $this->events->method('publishEnabled');
        $this->sessionEvents->method('publishAllSessionsRevoked');

        $this->invokeHandler($user->getEmail(), '123456', $currentSessionId);
    }

    public function testEmitsTwoFactorEnabledEvent(): void
    {
        $user = $this->createUserWithSecret();
        $this->configureUserLookupStub($user);
        $this->twoFactorCodeVerifier->method('verifyTotpForSetupOrFail');
        $this->configureRecoveryAndSessions();

        $this->events->expects($this->once())
            ->method('publishEnabled')
            ->with($user->getId(), $user->getEmail());

        $this->sessionEvents->method('publishAllSessionsRevoked');

        $this->invokeHandler($user->getEmail(), '123456', $this->faker->uuid());
    }

    public function testEmitsAllSessionsRevokedEvent(): void
    {
        $user = $this->createUserWithSecret();

        $this->configureUserLookupStub($user);
        $this->twoFactorCodeVerifier->method('verifyTotpForSetupOrFail');
        $this->expectBulkSessionRevocation($user, 'current-session-id', 1);
        $this->recoveryCodeBatchFactory->method('create')->willReturn([]);

        $this->events->method('publishEnabled');
        $this->sessionEvents->expects($this->once())
            ->method('publishAllSessionsRevoked')
            ->with($user->getId(), 'two_factor_enabled', 1);

        $this->invokeHandler($user->getEmail(), '123456', 'current-session-id');
    }

    private function expectNoConfirmSideEffects(): void
    {
        $this->twoFactorCodeVerifier->expects($this->never())
            ->method('verifyTotpForSetupOrFail');
        $this->userRepository->expects($this->never())->method('save');
        $this->recoveryCodeBatchFactory->expects($this->never())->method('create');
        $this->authSessionRepository->expects($this->never())
            ->method('revokeOtherActiveByUserId');
        $this->events->expects($this->never())->method('publishEnabled');
        $this->sessionEvents->expects($this->never())->method('publishAllSessionsRevoked');
    }

    private function configureUserLookup(User $user): void
    {
        $this->findUserByEmailQueryHandler
            ->expects($this->once())
            ->method('find')
            ->with($user->getEmail())
            ->willReturn($user);
    }

    private function configureUserLookupStub(User $user): void
    {
        $this->findUserByEmailQueryHandler->method('find')->willReturn($user);
    }

    private function expectTotpVerification(User $user, string $code): void
    {
        $this->twoFactorCodeVerifier->expects($this->once())
            ->method('verifyTotpForSetupOrFail')
            ->with($user, $code);
    }

    private function expectUserSavedWithTwoFactorEnabled(): void
    {
        $this->userRepository->expects($this->once())
            ->method('save')
            ->with($this->callback(static fn (User $user): bool => $user->isTwoFactorEnabled()));
    }

    /**
     * @param list<string> $expectedCodes
     */
    private function expectGeneratedRecoveryCodes(User $user, array $expectedCodes): void
    {
        $this->recoveryCodeBatchFactory->expects($this->once())
            ->method('create')
            ->with($user)
            ->willReturn($expectedCodes);
    }

    /**
     * @return list<string>
     */
    private function createExpectedRecoveryCodes(): array
    {
        return array_map(
            static fn (): string => (string) new Ulid(),
            array_fill(0, RecoveryCode::COUNT, null)
        );
    }

    private function configureRecoveryAndSessions(): void
    {
        $this->recoveryCodeBatchFactory->method('create')->willReturn([]);
        $this->authSessionRepository
            ->method('revokeOtherActiveByUserId')
            ->willReturn(0);
    }

    private function expectBulkSessionRevocation(
        User $user,
        string $currentSessionId,
        int $revokedCount
    ): void {
        $this->authSessionRepository
            ->expects($this->once())
            ->method('revokeOtherActiveByUserId')
            ->with(
                $user->getId(),
                $currentSessionId,
                $this->isInstanceOf(DateTimeImmutable::class)
            )
            ->willReturn($revokedCount);
    }

    private function invokeHandler(
        string $email,
        string $code,
        string $sessionId
    ): ConfirmTwoFactorCommandResponse {
        $handler = $this->createHandler();
        $command = new ConfirmTwoFactorCommand($email, $code, $sessionId);

        return $handler->__invoke($command);
    }

    private function invokeExpectingUnauthorized(string $email): void
    {
        $this->createHandler()->__invoke(
            new ConfirmTwoFactorCommand($email, '123456', $this->faker->uuid())
        );
    }

    private function createHandler(): ConfirmTwoFactorCommandHandler
    {
        return new ConfirmTwoFactorCommandHandler(
            $this->userRepository,
            new AuthenticatedUserResolver($this->findUserByEmailQueryHandler),
            $this->authSessionRepository,
            $this->twoFactorCodeVerifier,
            $this->recoveryCodeBatchFactory,
            $this->events,
            $this->sessionEvents,
        );
    }

    private function createUserWithSecret(): User
    {
        $user = $this->createUser($this->faker->email());
        $user->setTwoFactorSecret('encrypted-secret');

        return $user;
    }

    private function createUser(string $email): User
    {
        return $this->userFactory->create(
            $email,
            $this->faker->firstName(),
            $this->faker->password(),
            $this->uuidTransformer->transformFromString(
                $this->faker->uuid()
            )
        );
    }
}
