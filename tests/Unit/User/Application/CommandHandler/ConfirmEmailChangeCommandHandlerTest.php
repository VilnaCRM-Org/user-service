<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Shared\Application\Provider\CurrentTimestampProviderInterface;
use App\Shared\Domain\Bus\Event\DomainEvent;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory as SharedUuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\ConfirmEmailChangeCommand;
use App\User\Application\CommandHandler\ConfirmEmailChangeCommandHandler;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Application\Service\OtherSessionsRevoker;
use App\User\Domain\Collection\UserCollection;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Entity\User;
use App\User\Domain\Event\AllSessionsRevokedEvent;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\Event\UserUpdatedEvent;
use App\User\Domain\Exception\DuplicateEmailException;
use App\User\Domain\Exception\EmailChangeTokenExpiredException;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use ArrayObject;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

final class ConfirmEmailChangeCommandHandlerTest extends UnitTestCase
{
    private EventBusInterface&MockObject $eventBus;
    private UserRepositoryInterface&MockObject $userRepository;
    private EmailChangeRequestRepositoryInterface&MockObject $requestRepository;
    private CurrentTimestampProviderInterface&MockObject $clock;
    private OtherSessionsRevoker|MockObject $revoker;
    private UserUpdateEventFactoryInterface&MockObject $eventFactory;
    private ConfirmEmailChangeCommandHandler $handler;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->eventBus = $this->createMock(EventBusInterface::class);
        $eventIdFactory = $this->createMock(EventIdFactoryInterface::class);
        $eventIdFactory->method('generate')->willReturn('event-id');
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->requestRepository = $this->createMock(EmailChangeRequestRepositoryInterface::class);
        $this->eventFactory = $this->createMock(UserUpdateEventFactoryInterface::class);
        $this->clock = $this->createMock(CurrentTimestampProviderInterface::class);
        $this->revoker = $this->createMock(OtherSessionsRevoker::class);
        $this->clock->method('currentTimestamp')->willReturnCallback(static fn (): int => time());
        $this->handler = new ConfirmEmailChangeCommandHandler(
            $this->eventBus,
            $eventIdFactory,
            $this->userRepository,
            $this->requestRepository,
            $this->eventFactory,
            $this->clock,
            $this->revoker,
        );
    }

    public function testSwitchesTheAddressAndPublishesTheChange(): void
    {
        $user = $this->user('old@example.com');
        $user->setPendingEmail('new@example.com');
        $this->userRepository->method('findByEmailCaseInsensitive')
            ->willReturn(new UserCollection());
        [$changed, $updated] = $this->expectEventsCreated($user);
        $this->expectSwitchPersisted($user);
        $revoked = new AllSessionsRevokedEvent($user->getId(), 'email_change', 3, 'event-id');
        $this->revoker->expects($this->once())
            ->method('revoke')
            ->with($user->getId(), '', 'email_change', 'event-id')
            ->willReturn($revoked);
        $published = $this->capturePublished();

        $this->confirm($user, '+1 hour');

        $this->assertSame('new@example.com', $user->getEmail());
        $this->assertTrue($user->isConfirmed());
        $this->assertNull($user->getPendingEmail());
        $this->assertSame([$changed, $updated, $revoked], $published->getArrayCopy());
    }

    public function testAnExpiredRequestIsDroppedAndRejected(): void
    {
        $user = $this->user('old@example.com');
        $user->setPendingEmail('new@example.com');
        $this->expectSwitchPersisted($user);
        $this->eventBus->expects($this->never())->method('publish');
        $this->revoker->expects($this->never())->method('revoke');

        try {
            $this->confirm($user, '-1 hour');
            $this->fail('Expected EmailChangeTokenExpiredException.');
        } catch (EmailChangeTokenExpiredException) {
            $this->assertSame('old@example.com', $user->getEmail());
            $this->assertNull($user->getPendingEmail());
        }
    }

    public function testExpiryIsJudgedByTheInjectedClock(): void
    {
        $clock = $this->createMock(CurrentTimestampProviderInterface::class);
        $clock->method('currentTimestamp')->willReturn(time() + 7200);
        $handler = new ConfirmEmailChangeCommandHandler(
            $this->eventBus,
            $this->createMock(EventIdFactoryInterface::class),
            $this->userRepository,
            $this->requestRepository,
            $this->eventFactory,
            $clock,
            $this->revoker,
        );
        $user = $this->user('old@example.com');
        $this->eventBus->expects($this->never())->method('publish');

        $this->expectException(EmailChangeTokenExpiredException::class);

        $handler->__invoke(
            new ConfirmEmailChangeCommand($user, $this->request($user, '+1 hour'))
        );
    }

    public function testAnAddressTakenByAnotherAccountBlocksTheSwitch(): void
    {
        $user = $this->user('old@example.com');
        $user->setPendingEmail('new@example.com');
        $this->userRepository->method('findByEmailCaseInsensitive')
            ->willReturn(new UserCollection([$this->user('new@example.com')]));
        $this->userRepository->expects($this->once())->method('save')->with($user);
        $this->requestRepository->expects($this->once())
            ->method('deleteByUserId')
            ->with($user->getId());
        $this->eventBus->expects($this->never())->method('publish');

        try {
            $this->confirm($user, '+1 hour');
            $this->fail('Expected DuplicateEmailException.');
        } catch (DuplicateEmailException) {
            $this->assertSame('old@example.com', $user->getEmail());
            $this->assertNull($user->getPendingEmail());
        }
    }

    public function testTheAccountItselfDoesNotCountAsADuplicate(): void
    {
        $user = $this->user('old@example.com');
        $user->setPendingEmail('Old@Example.com');
        $this->userRepository->method('findByEmailCaseInsensitive')
            ->willReturn(new UserCollection([$user]));
        $this->eventFactory->method('createEmailChanged')
            ->willReturn(
                new EmailChangedEvent(
                    $user->getId(),
                    'Old@Example.com',
                    'old@example.com',
                    'event-id'
                )
            );
        $this->eventFactory->method('createUserUpdated')
            ->willReturn(new UserUpdatedEvent(
                $user->getId(),
                'Old@Example.com',
                null,
                false,
                'event-id'
            ));

        $request = $this->request($user, '+1 hour', 'Old@Example.com');
        $this->handler->__invoke(new ConfirmEmailChangeCommand($user, $request));

        $this->assertSame('Old@Example.com', $user->getEmail());
    }

    /**
     * @return ArrayObject<int, DomainEvent>
     */
    private function capturePublished(): ArrayObject
    {
        $published = new ArrayObject();
        $this->eventBus->expects($this->once())
            ->method('publish')
            ->willReturnCallback(static function (DomainEvent ...$events) use ($published): void {
                $published->exchangeArray($events);
            });

        return $published;
    }

    private function confirm(User $user, string $expiresIn): void
    {
        $this->handler->__invoke(
            new ConfirmEmailChangeCommand($user, $this->request($user, $expiresIn))
        );
    }

    /**
     * @return array{EmailChangedEvent, UserUpdatedEvent}
     */
    private function expectEventsCreated(User $user): array
    {
        $id = $user->getId();
        $changed = new EmailChangedEvent($id, 'new@example.com', 'old@example.com', 'event-id');
        $this->eventFactory->expects($this->once())
            ->method('createEmailChanged')
            ->with($user, 'old@example.com', 'event-id')
            ->willReturn($changed);
        $updated = new UserUpdatedEvent(
            $id,
            'new@example.com',
            'old@example.com',
            false,
            'event-id'
        );
        $this->eventFactory->expects($this->once())
            ->method('createUserUpdated')
            ->with($user, 'old@example.com', false, 'event-id')
            ->willReturn($updated);

        return [$changed, $updated];
    }

    private function expectSwitchPersisted(User $user): void
    {
        $this->userRepository->expects($this->once())->method('save')->with($user);
        $this->requestRepository->expects($this->once())
            ->method('deleteByUserId')
            ->with($user->getId());
    }

    private function request(
        User $user,
        string $expiresIn,
        string $newEmail = 'new@example.com'
    ): EmailChangeRequest {
        return new EmailChangeRequest(
            'c',
            'x',
            $user->getId(),
            $user->getEmail(),
            $newEmail,
            new DateTimeImmutable($expiresIn),
            new DateTimeImmutable()
        );
    }

    private function user(string $email): User
    {
        return (new UserFactory())->create(
            $email,
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new SharedUuidFactory()))
                ->transformFromString($this->faker->uuid())
        );
    }
}
