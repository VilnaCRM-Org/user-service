<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Event\DomainEvent;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory as SharedUuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\SetPasswordCommand;
use App\User\Application\CommandHandler\SetPasswordCommandHandler;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Application\Service\OtherSessionsRevoker;
use App\User\Application\Validator\StepUpAuthenticationValidator;
use App\User\Domain\Contract\PasswordHasherInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Event\AllSessionsRevokedEvent;
use App\User\Domain\Event\PasswordChangedEvent;
use App\User\Domain\Event\UserUpdatedEvent;
use App\User\Domain\Exception\PasswordAlreadySetException;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\UserRepositoryInterface;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;

final class SetPasswordCommandHandlerTest extends UnitTestCase
{
    private EventBusInterface&MockObject $eventBus;
    private PasswordHasherInterface&MockObject $hasher;
    private UserRepositoryInterface&MockObject $userRepository;
    private UserUpdateEventFactoryInterface&MockObject $eventFactory;
    private StepUpAuthenticationValidator&MockObject $stepUp;
    private OtherSessionsRevoker&MockObject $revoker;
    private SetPasswordCommandHandler $handler;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->eventBus = $this->createMock(EventBusInterface::class);
        $this->hasher = $this->createMock(PasswordHasherInterface::class);
        $eventIdFactory = $this->createMock(EventIdFactoryInterface::class);
        $eventIdFactory->method('generate')->willReturn('event-id');
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->eventFactory = $this->createMock(UserUpdateEventFactoryInterface::class);
        $this->stepUp = $this->createMock(StepUpAuthenticationValidator::class);
        $this->revoker = $this->createMock(OtherSessionsRevoker::class);
        $this->handler = new SetPasswordCommandHandler(
            $this->eventBus,
            $this->hasher,
            $eventIdFactory,
            $this->userRepository,
            $this->eventFactory,
            $this->stepUp,
            $this->revoker,
        );
    }

    public function testSetsTheFirstPasswordAfterStepUpAndRevokesOtherSessions(): void
    {
        $user = $this->user(false);
        $this->stepUp->expects($this->once())->method('assertStepUp')->with($user, 'sid', '123456');
        $this->hasher->expects($this->once())->method('hash')
            ->with('New1password')->willReturn('new-hash');
        $revoked = $this->expectEventsAndRevocation($user);
        $this->userRepository->expects($this->once())->method('save')->with($user);
        $published = [];
        $this->eventBus->expects($this->once())
            ->method('publish')
            ->willReturnCallback(static function (DomainEvent ...$events) use (&$published): void {
                $published = $events;
            });

        $this->handler->__invoke(new SetPasswordCommand($user, 'New1password', 'sid', '123456'));

        $this->assertSame('new-hash', $user->getPassword());
        $this->assertTrue($user->hasPassword());
        $this->assertCount(3, $published);
        $this->assertSame($revoked, $published[2]);
    }

    public function testRejectsWhenStepUpFailsAndChangesNothing(): void
    {
        $user = $this->user(false);
        $original = $user->getPassword();
        $this->stepUp->method('assertStepUp')
            ->willThrowException(new AccessDeniedHttpException('Re-authentication required.'));
        $this->hasher->expects($this->never())->method('hash');
        $this->userRepository->expects($this->never())->method('save');
        $this->eventBus->expects($this->never())->method('publish');

        try {
            $this->handler->__invoke(new SetPasswordCommand($user, 'New1password', 'sid'));
            $this->fail('Expected AccessDeniedHttpException.');
        } catch (AccessDeniedHttpException) {
            $this->assertSame($original, $user->getPassword());
            $this->assertFalse($user->hasPassword());
        }
    }

    public function testRejectsAnAccountThatAlreadyHasAKnownPassword(): void
    {
        $user = $this->user(true);
        $original = $user->getPassword();
        $this->hasher->method('hash')->willReturn('new-hash');
        $this->stepUp->expects($this->never())->method('assertStepUp');
        $this->userRepository->expects($this->never())->method('save');
        $this->revoker->expects($this->never())->method('revoke');
        $this->eventBus->expects($this->never())->method('publish');

        try {
            $this->handler->__invoke(new SetPasswordCommand($user, 'New1password', 'sid'));
            $this->fail('Expected PasswordAlreadySetException.');
        } catch (PasswordAlreadySetException) {
            $this->assertSame($original, $user->getPassword());
        }
    }

    private function expectEventsAndRevocation(User $user): AllSessionsRevokedEvent
    {
        $this->eventFactory->method('createPasswordChanged')
            ->willReturn(new PasswordChangedEvent($user->getId(), $user->getEmail(), 'event-id'));
        $this->eventFactory->expects($this->once())
            ->method('createUserUpdated')
            ->with($user, null, false, 'event-id')
            ->willReturn(new UserUpdatedEvent(
                $user->getId(),
                $user->getEmail(),
                null,
                false,
                'event-id'
            ));
        $revoked = new AllSessionsRevokedEvent($user->getId(), 'password_change', 1, 'event-id');
        $this->revoker->expects($this->once())
            ->method('revoke')
            ->with($user->getId(), 'sid', 'password_change', 'event-id')
            ->willReturn($revoked);

        return $revoked;
    }

    private function user(bool $hasPassword): User
    {
        $user = (new UserFactory())->create(
            $this->faker->unique()->email(),
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new SharedUuidFactory()))
                ->transformFromString($this->faker->uuid())
        );
        $user->setHasPassword($hasPassword);

        return $user;
    }
}
