<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory as SharedUuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\UpdateUserCommand;
use App\User\Application\CommandHandler\UpdateUserCommandHandler;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Domain\Contract\PasswordHasherInterface;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Event\UserUpdatedEvent;
use App\User\Domain\Factory\Event\SessionRevocationEventFactoryInterface;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\AuthRefreshTokenRepositoryInterface;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Domain\ValueObject\UserUpdate;
use PHPUnit\Framework\MockObject\MockObject;

/**
 * UpdateUserCommandHandler tells UserUpdatedEvent whether the full name
 * changed, so that notification-service can announce "name changed".
 */
final class UpdateUserCommandHandlerFullNameFlagTest extends UnitTestCase
{
    private EventBusInterface&MockObject $eventBus;
    private UserUpdateEventFactoryInterface&MockObject $userUpdateEventFactory;
    private UpdateUserCommandHandler $handler;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->eventBus = $this->createMock(EventBusInterface::class);
        $this->userUpdateEventFactory = $this->createMock(UserUpdateEventFactoryInterface::class);
        $passwordHasher = $this->createMock(PasswordHasherInterface::class);
        $passwordHasher->method('verify')->willReturn(true);
        $passwordHasher->method('hash')->willReturn($this->faker->sha256());
        $eventIdFactory = $this->createMock(EventIdFactoryInterface::class);
        $eventIdFactory->method('generate')->willReturn($this->faker->uuid());

        $this->handler = new UpdateUserCommandHandler(
            $this->eventBus,
            $passwordHasher,
            $this->createMock(AuthSessionRepositoryInterface::class),
            $this->createMock(AuthRefreshTokenRepositoryInterface::class),
            $eventIdFactory,
            $this->createMock(UserRepositoryInterface::class),
            $this->createMock(SessionRevocationEventFactoryInterface::class),
            $this->userUpdateEventFactory,
        );
    }

    public function testFlagsAChangedFullName(): void
    {
        $user = $this->createUser();

        $this->assertFlagIsPassedOn($user, $user->getInitials() . ' Renamed', true);
    }

    public function testDoesNotFlagAnUnchangedFullName(): void
    {
        $user = $this->createUser();

        $this->assertFlagIsPassedOn($user, $user->getInitials(), false);
    }

    private function assertFlagIsPassedOn(
        UserInterface $user,
        string $newInitials,
        bool $expectedFlag
    ): void {
        $password = $this->faker->password();
        $update = new UserUpdate($user->getEmail(), $newInitials, $password, $password);
        $event = new UserUpdatedEvent(
            $user->getId(),
            $user->getEmail(),
            null,
            $expectedFlag,
            $this->faker->uuid()
        );
        $this->userUpdateEventFactory->expects($this->once())
            ->method('createUserUpdated')
            ->with($user, null, $expectedFlag, $this->anything())
            ->willReturn($event);
        $this->eventBus->expects($this->once())->method('publish')->with($event);

        $this->handler->__invoke(new UpdateUserCommand($user, $update, $this->faker->uuid()));
    }

    private function createUser(): UserInterface
    {
        return (new UserFactory())->create(
            $this->faker->email(),
            $this->faker->firstName() . ' ' . $this->faker->lastName(),
            $this->faker->password(),
            (new UuidTransformer(new SharedUuidFactory()))
                ->transformFromString($this->faker->uuid())
        );
    }
}
