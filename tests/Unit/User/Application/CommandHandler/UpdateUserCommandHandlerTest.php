<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Event\DomainEvent;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory as SharedUuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\UpdateUserCommand;
use App\User\Application\CommandHandler\UpdateUserCommandHandler;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Application\Service\OtherSessionsRevoker;
use App\User\Application\Validator\UpdateUserAuthorizationValidator;
use App\User\Domain\Contract\PasswordHasherInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Event\AllSessionsRevokedEvent;
use App\User\Domain\Event\EmailChangeRequestedEvent;
use App\User\Domain\Event\PasswordChangedEvent;
use App\User\Domain\Event\UserUpdatedEvent;
use App\User\Domain\Exception\InvalidPasswordException;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Domain\ValueObject\UserUpdate;
use PHPUnit\Framework\MockObject\MockObject;

final class UpdateUserCommandHandlerTest extends UnitTestCase
{
    private const EVENT_ID = 'event-id';

    private EventBusInterface&MockObject $eventBus;
    private PasswordHasherInterface&MockObject $passwordHasher;
    private EventIdFactoryInterface&MockObject $eventIdFactory;
    private UserRepositoryInterface&MockObject $userRepository;
    private UserUpdateEventFactoryInterface&MockObject $eventFactory;
    private UpdateUserAuthorizationValidator|MockObject $authorizationValidator;
    private OtherSessionsRevoker|MockObject $revoker;
    private EmailChangeRequestRepositoryInterface&MockObject $requestRepository;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->eventBus = $this->createMock(EventBusInterface::class);
        $this->passwordHasher = $this->createMock(PasswordHasherInterface::class);
        $this->eventIdFactory = $this->createMock(EventIdFactoryInterface::class);
        $this->eventIdFactory->method('generate')->willReturn(self::EVENT_ID);
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->eventFactory = $this->createMock(UserUpdateEventFactoryInterface::class);
        $this->authorizationValidator = $this->createMock(UpdateUserAuthorizationValidator::class);
        $this->revoker = $this->createMock(OtherSessionsRevoker::class);
        $this->requestRepository = $this->createMock(EmailChangeRequestRepositoryInterface::class);
    }

    public function testRejectedAuthorizationStopsBeforeAnyChange(): void
    {
        $user = $this->createUser();
        $update = new UserUpdate($user->getEmail(), 'NE', 'New1password', 'x');
        $command = new UpdateUserCommand($user, $update, 'sid');
        $this->authorizationValidator->expects($this->once())
            ->method('validate')
            ->with($command)
            ->willThrowException(new InvalidPasswordException());
        $this->userRepository->expects($this->never())->method('save');
        $this->eventBus->expects($this->never())->method('publish');

        $this->expectException(InvalidPasswordException::class);

        $this->createHandler()->__invoke($command);
    }

    public function testInitialsOnlyUpdateKeepsThePasswordHashAndSendsNoPasswordEvent(): void
    {
        $user = $this->createUser();
        $hash = $user->getPassword();
        $command = new UpdateUserCommand($user, new UserUpdate($user->getEmail(), 'NE'), 'sid');
        $this->passwordHasher->expects($this->never())->method('hash');
        $this->eventFactory->expects($this->never())->method('createPasswordChanged');
        $this->revoker->expects($this->never())->method('revoke');
        $this->userRepository->expects($this->once())->method('save')->with($user);
        $this->stubUserUpdated($user);

        $published = $this->captureEvents();
        $this->createHandler()->__invoke($command);

        $this->assertSame('NE', $user->getInitials());
        $this->assertSame($hash, $user->getPassword());
        $this->assertCount(1, $published());
        $this->assertInstanceOf(UserUpdatedEvent::class, $published()[0]);
    }

    public function testPasswordChangeHashesRevokesOtherSessionsAndPublishesBothEvents(): void
    {
        $user = $this->createUser();
        $command = new UpdateUserCommand(
            $user,
            new UserUpdate($user->getEmail(), 'NE', 'New1password', 'Old1password'),
            'current-sid'
        );
        $this->passwordHasher->expects($this->once())
            ->method('hash')
            ->with('New1password')
            ->willReturn('new-hash');
        $this->eventFactory->method('createPasswordChanged')
            ->willReturn(new PasswordChangedEvent(
                $user->getId(),
                $user->getEmail(),
                self::EVENT_ID
            ));
        $revoked = $this->expectSessionsRevoked($user);
        $this->stubUserUpdated($user);

        $published = $this->captureEvents();
        $this->createHandler()->__invoke($command);

        $this->assertSame('new-hash', $user->getPassword());
        $this->assertContainsOnlyInstancesOf(DomainEvent::class, $published());
        $this->assertCount(3, $published());
        $this->assertSame($revoked, $published()[2]);
    }

    public function testUnchangedPasswordIsNotRehashedOrRevoked(): void
    {
        $user = $this->createUser();
        $command = new UpdateUserCommand(
            $user,
            new UserUpdate($user->getEmail(), 'NE', 'Same1password', 'Same1password'),
            'sid'
        );
        $this->passwordHasher->expects($this->never())->method('hash');
        $this->revoker->expects($this->never())->method('revoke');
        $this->stubUserUpdated($user);

        $this->captureEvents();
        $this->createHandler()->__invoke($command);
    }

    public function testEmailChangeIsOnlyRequestedAndReportsThePreviousAddress(): void
    {
        $user = $this->createUser();
        $previous = $user->getEmail();
        $command = new UpdateUserCommand($user, new UserUpdate('new@example.com', 'NE'), 'sid');
        $requested = $this->expectEmailChangeRequested($user, $previous);
        $this->revoker->expects($this->never())->method('revoke');

        $published = $this->captureEvents();
        $this->createHandler()->__invoke($command);

        $this->assertSame($previous, $user->getEmail());
        $this->assertSame('new@example.com', $user->getPendingEmail());
        $this->assertSame($requested, $published()[0]);
    }

    public function testSubmittingTheCurrentAddressWithdrawsThePendingChangeAndItsRequest(): void
    {
        $user = $this->createUser();
        $user->setPendingEmail('new@example.com');
        $update = new UserUpdate(strtoupper($user->getEmail()), 'NE');
        $this->stubUserUpdated($user);
        $this->userRepository->expects($this->once())->method('save')->with($user);
        $this->requestRepository->expects($this->once())
            ->method('deleteByUserId')
            ->with($user->getId());
        $this->eventFactory->expects($this->never())->method('createEmailChangeRequested');

        $this->captureEvents();
        $this->createHandler()->__invoke(new UpdateUserCommand($user, $update, 'sid'));

        $this->assertNull($user->getPendingEmail());
    }

    public function testRequestingANewAddressLeavesTheStoredRequestToTheSubscriber(): void
    {
        $user = $this->createUser();
        $this->expectEmailChangeRequested($user, $user->getEmail());
        $this->requestRepository->expects($this->never())->method('deleteByUserId');

        $this->captureEvents();
        $this->createHandler()->__invoke(
            new UpdateUserCommand($user, new UserUpdate('new@example.com', 'NE'), 'sid')
        );
    }

    private function stubUserUpdated(User $user): void
    {
        $this->eventFactory->method('createUserUpdated')
            ->willReturn(
                new UserUpdatedEvent(
                    $user->getId(),
                    $user->getEmail(),
                    null,
                    true,
                    self::EVENT_ID
                )
            );
    }

    private function expectEmailChangeRequested(
        User $user,
        string $previous
    ): EmailChangeRequestedEvent {
        $requested = new EmailChangeRequestedEvent(
            $user->getId(),
            $previous,
            'new@example.com',
            self::EVENT_ID
        );
        $this->eventFactory->expects($this->once())
            ->method('createEmailChangeRequested')
            ->with($user, 'new@example.com', self::EVENT_ID)
            ->willReturn($requested);
        $this->eventFactory->expects($this->once())
            ->method('createUserUpdated')
            ->with($user, null, true, self::EVENT_ID)
            ->willReturn(
                new UserUpdatedEvent($user->getId(), $previous, null, true, self::EVENT_ID)
            );

        return $requested;
    }

    private function expectSessionsRevoked(User $user): AllSessionsRevokedEvent
    {
        $id = $user->getId();
        $revoked = new AllSessionsRevokedEvent($id, 'password_change', 2, self::EVENT_ID);
        $this->revoker->expects($this->once())
            ->method('revoke')
            ->with($user->getId(), 'current-sid', 'password_change', self::EVENT_ID)
            ->willReturn($revoked);

        return $revoked;
    }

    /**
     * @return callable(): array<int, DomainEvent>
     */
    private function captureEvents(): callable
    {
        $events = [];
        $this->eventBus->expects($this->once())
            ->method('publish')
            ->willReturnCallback(static function (DomainEvent ...$published) use (&$events): void {
                $events = $published;
            });

        return static function () use (&$events): array {
            return $events;
        };
    }

    private function createUser(): User
    {
        return (new UserFactory())->create(
            $this->faker->unique()->email(),
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new SharedUuidFactory()))
                ->transformFromString($this->faker->uuid())
        );
    }

    private function createHandler(): UpdateUserCommandHandler
    {
        return new UpdateUserCommandHandler(
            $this->eventBus,
            $this->passwordHasher,
            $this->eventIdFactory,
            $this->userRepository,
            $this->eventFactory,
            $this->authorizationValidator,
            $this->revoker,
            $this->requestRepository,
        );
    }
}
