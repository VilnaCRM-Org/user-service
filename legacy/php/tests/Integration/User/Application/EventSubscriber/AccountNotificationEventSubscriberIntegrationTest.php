<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Application\EventSubscriber;

use App\Shared\Domain\Factory\UuidFactoryInterface;
use App\Tests\Shared\Bus\Support\BusEnvelopeEncoderFixture;
use App\Tests\Shared\Bus\Support\RecordingBusEnvelopePublisher;
use App\User\Application\Command\ConfirmEmailChangeCommand;
use App\User\Application\Command\UpdateUserCommand;
use App\User\Application\CommandHandler\ConfirmEmailChangeCommandHandler;
use App\User\Application\CommandHandler\UpdateUserCommandHandler;
use App\User\Application\Message\PublishAccountNotificationMessage;
use App\User\Application\MessageHandler\PublishAccountNotificationMessageHandler;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\UserFactoryInterface;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Domain\ValueObject\UserUpdate;
use App\User\Infrastructure\Publisher\PasswordResetConfirmationPublisherInterface;
use DateTimeImmutable;
use RuntimeException;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Transport\TransportInterface;
use Symfony\Component\PasswordHasher\Hasher\PasswordHasherFactoryInterface;
use Symfony\Component\Uid\Factory\UlidFactory;

final class AccountNotificationEventSubscriberIntegrationTest extends
    UserEventSubscriberIntegrationTestCase
{
    private const V5_UUID =
        '/^[0-9a-f]{8}-[0-9a-f]{4}-5[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/';

    private TransportInterface $transport;
    private RecordingBusEnvelopePublisher $publisher;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->transport = $this->container->get('test.messenger.transport.notification-events');
        $this->publisher = $this->container->get(RecordingBusEnvelopePublisher::class);
        $this->drainTransport();
    }

    public function testPasswordAndNameChangeQueueExactlyOneNotificationEach(): void
    {
        $user = $this->createUserWithPassword('oldPASSWORD1');
        $initials = $user->getInitials();

        $this->update($user, 'oldPASSWORD1', 'newPASSWORD2', $initials . 'X');

        $queued = $this->drainTransport();
        self::assertSame(
            ['user.account.name_changed', 'user.account.password_changed'],
            $this->sortedTypes($queued)
        );
        $json = implode('', array_map($this->json(...), $queued));
        self::assertStringNotContainsString($user->getEmail(), $json);
        self::assertStringNotContainsString($initials, $json);
        self::assertSame([$user->getId()], array_values(array_unique($this->owners($queued))));
        self::assertMatchesRegularExpression(self::V5_UUID, $queued[0]->envelope->id());
    }

    public function testAConfirmedPasswordResetQueuesOneNotificationWithoutPii(): void
    {
        $user = $this->createUserWithPassword('oldPASSWORD1');

        $this->container->get(PasswordResetConfirmationPublisherInterface::class)
            ->publish($user);

        $queued = $this->drainTransport();
        self::assertSame(['user.account.password_reset'], $this->sortedTypes($queued));
        self::assertSame(['code' => 'password_reset'], $queued[0]->envelope->data());
        self::assertSame([$user->getId()], $this->owners($queued));
        self::assertStringNotContainsString($user->getEmail(), $this->json($queued[0]));
    }

    public function testAnUpdateThatChangesNothingQueuesNoNotification(): void
    {
        $user = $this->createUserWithPassword('oldPASSWORD1');

        $this->update($user, 'oldPASSWORD1', 'oldPASSWORD1', $user->getInitials());

        self::assertSame([], $this->drainTransport());
    }

    public function testAConfirmedEmailChangeQueuesItsNotificationsWithoutTheAddress(): void
    {
        $user = $this->createUserWithPassword('oldPASSWORD1');
        $previousEmail = $user->getEmail();
        $newEmail = 'changed-' . $previousEmail;
        $this->trackUserEmailForCleanup($newEmail);

        $this->update($user, 'oldPASSWORD1', 'oldPASSWORD1', $user->getInitials(), $newEmail);
        self::assertSame([], $this->drainTransport());

        $this->confirmEmailChange($user);

        $queued = $this->drainTransport();
        $types = ['user.account.all_sessions_revoked', 'user.account.email_changed'];
        self::assertSame($types, $this->sortedTypes($queued));
        $json = implode("\n", array_map($this->json(...), $queued));
        self::assertStringNotContainsString($newEmail, $json);
        self::assertStringNotContainsString($previousEmail, $json);
    }

    public function testTheWorkerPublishesTheQueuedEnvelopeAndAReplayKeepsItsId(): void
    {
        $message = $this->queuePasswordChange();

        $this->workerHandles($message);
        $this->workerHandles($message);

        $published = $this->publisher->published();
        self::assertCount(2, $published);
        self::assertSame($published[0]->id(), $published[1]->id());
        self::assertSame('user.account.password_changed', $published[0]->type());
    }

    public function testABrokerOutageDoesNotFailThePasswordChangeAndTheRetrySucceeds(): void
    {
        $this->publisher->simulateBrokerOutage();
        $message = $this->queuePasswordChange();

        $failed = false;
        try {
            $this->workerHandles($message);
        } catch (RuntimeException) {
            $failed = true;
        }

        self::assertTrue($failed, 'The worker must fail the message while the broker is down.');
        self::assertSame([], $this->publisher->published());
        $this->publisher->restoreBroker();
        $this->workerHandles($message);
        self::assertCount(1, $this->publisher->published());
    }

    private function queuePasswordChange(): PublishAccountNotificationMessage
    {
        $user = $this->createUserWithPassword('oldPASSWORD1');
        $this->update($user, 'oldPASSWORD1', 'newPASSWORD2', $user->getInitials());

        $passwordChanges = array_filter(
            $this->drainTransport(),
            static fn (PublishAccountNotificationMessage $message): bool => $message->envelope
                ->type() === 'user.account.password_changed'
        );
        self::assertCount(1, $passwordChanges);

        return array_values($passwordChanges)[0];
    }

    private function workerHandles(PublishAccountNotificationMessage $message): void
    {
        ($this->container->get(PublishAccountNotificationMessageHandler::class))($message);
    }

    private function update(
        User $user,
        string $oldPassword,
        string $newPassword,
        string $initials,
        ?string $email = null
    ): void {
        $update = new UserUpdate(
            $email ?? $user->getEmail(),
            $initials,
            $newPassword,
            $oldPassword
        );
        $this->container->get(UpdateUserCommandHandler::class)
            ->__invoke(new UpdateUserCommand($user, $update, $this->recentSessionId($user)));
    }

    /**
     * An e-mail change needs a sign-in inside the sudo-mode window.
     */
    private function recentSessionId(User $user): string
    {
        $sessionId = (string) $this->container->get(UlidFactory::class)->create();
        $signedInAt = new DateTimeImmutable('-1 minute');
        $this->container->get(AuthSessionRepositoryInterface::class)->save(new AuthSession(
            $sessionId,
            $user->getId(),
            '203.0.113.7',
            'AccountNotificationEventSubscriberIntegrationTest',
            $signedInAt,
            $signedInAt->modify('+15 minutes'),
            false
        ));

        return $sessionId;
    }

    private function confirmEmailChange(User $user): void
    {
        $request = $this->container->get(EmailChangeRequestRepositoryInterface::class)
            ->findByUserId($user->getId());
        self::assertNotNull($request);

        $this->container->get(ConfirmEmailChangeCommandHandler::class)
            ->__invoke(new ConfirmEmailChangeCommand($user, $request));
    }

    /**
     * @return list<PublishAccountNotificationMessage>
     */
    private function drainTransport(): array
    {
        $messages = [];

        do {
            $envelopes = iterator_to_array($this->transport->get(), false);
            $messages = [
                ...$messages,
                ...array_map($this->acknowledged(...), $envelopes),
            ];
        } while ($envelopes !== []);

        return $messages;
    }

    private function acknowledged(Envelope $envelope): PublishAccountNotificationMessage
    {
        $this->transport->ack($envelope);

        return $envelope->getMessage();
    }

    /**
     * @param list<PublishAccountNotificationMessage> $messages
     *
     * @return list<string>
     */
    private function sortedTypes(array $messages): array
    {
        $types = array_map(
            static fn (PublishAccountNotificationMessage $message): string => $message->envelope
                ->type(),
            $messages
        );
        sort($types);

        return $types;
    }

    /**
     * @param list<PublishAccountNotificationMessage> $messages
     *
     * @return list<string|null>
     */
    private function owners(array $messages): array
    {
        return array_map(
            static fn (PublishAccountNotificationMessage $message): ?string => $message->envelope
                ->userId(),
            $messages
        );
    }

    private function json(PublishAccountNotificationMessage $message): string
    {
        return BusEnvelopeEncoderFixture::encode($message->envelope);
    }

    private function createUserWithPassword(string $plainPassword): User
    {
        $email = $this->faker->unique()->email();
        $this->trackUserEmailForCleanup($email);
        $user = $this->container->get(UserFactoryInterface::class)->create(
            $email,
            strtoupper($this->faker->lexify('????')),
            $this->container->get(PasswordHasherFactoryInterface::class)
                ->getPasswordHasher(User::class)
                ->hash($plainPassword),
            $this->container->get(UuidFactoryInterface::class)->create($this->faker->uuid())
        );
        $this->container->get(UserRepositoryInterface::class)->save($user);

        return $user;
    }
}
