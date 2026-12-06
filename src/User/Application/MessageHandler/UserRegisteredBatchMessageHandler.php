<?php

declare(strict_types=1);

namespace App\User\Application\MessageHandler;

use App\Shared\Application\Bus\Guard\IdempotentMessageGuard;
use App\Shared\Application\Factory\DelayedEnvelopeFactory;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Domain\ValueObject\GuardOutcome;
use App\User\Application\Factory\UserRegisteredEventIdFactory;
use App\User\Application\Message\UserRegisteredMessage;
use App\User\Domain\Factory\Event\UserRegisteredEventFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use Symfony\Component\Messenger\Handler\Acknowledger;
use Symfony\Component\Messenger\Handler\BatchHandlerInterface;
use Symfony\Component\Messenger\Handler\BatchHandlerTrait;
use Symfony\Component\Messenger\MessageBusInterface;

/**
 * Registers a user once per message.
 *
 * The id of the registration event is derived from the idempotency key of the message, so a
 * second publication, for example by a worker that stalled past its lease, carries the same
 * event id. Consumers of the event de-duplicate it by the key "eventClass:eventId".
 *
 * A message that another worker holds is not failed. It is sent again with a delay of the
 * lease, so it does not spend the retry budget of the transport, and acknowledged.
 */
final class UserRegisteredBatchMessageHandler implements BatchHandlerInterface
{
    use BatchHandlerTrait;

    public function __construct(
        private UserRepositoryInterface $userRepository,
        private EventBusInterface $eventBus,
        private UserRegisteredEventFactoryInterface $registeredEventFactory,
        private IdempotentMessageGuard $guard,
        private MessageBusInterface $bus,
        private UserRegisteredEventIdFactory $eventIdFactory,
        private DelayedEnvelopeFactory $delayedEnvelopeFactory,
    ) {
    }

    public function __invoke(
        UserRegisteredMessage $message,
        Acknowledger $ack
    ): mixed {
        return $this->handle($message, $ack);
    }

    /**
     * @param list<array{0: UserRegisteredMessage, 1: Acknowledger}> $jobs
     */
    #[\Override]
    private function process(array $jobs): void
    {
        foreach ($jobs as [$message, $ack]) {
            $this->handleJob($message, $ack);
        }
    }

    private function handleJob(
        UserRegisteredMessage $message,
        Acknowledger $ack
    ): void {
        try {
            $outcome = $this->guard->run(
                UserRegisteredMessage::class,
                $message->idempotencyKey(),
                fn () => $this->register($message)
            );

            if ($outcome === GuardOutcome::Busy) {
                $this->reschedule($message);
            }

            $ack->ack($message->user);
        } catch (\Throwable $e) {
            $ack->nack($e);
        }
    }

    private function register(UserRegisteredMessage $message): void
    {
        $user = $message->user;
        $this->userRepository->save($user);
        $this->eventBus->publish(
            $this->registeredEventFactory->create(
                $user,
                $this->eventIdFactory->create($message)
            )
        );
    }

    private function reschedule(UserRegisteredMessage $message): void
    {
        $this->bus->dispatch($this->delayedEnvelopeFactory->create($message));
    }
}
