<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Middleware;

use App\Shared\Application\Bus\Guard\BusyMessageRescheduler;
use App\Shared\Application\Bus\Guard\IdempotentMessageGuard;
use App\Shared\Application\Bus\Idempotency\IdempotentMessageInterface;
use App\Shared\Application\Bus\Idempotency\SelfGuardedMessageInterface;
use App\Shared\Domain\ValueObject\GuardOutcome;
use App\Shared\Infrastructure\Bus\Stamp\IdempotencyStamp;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Middleware\MiddlewareInterface;
use Symfony\Component\Messenger\Middleware\StackInterface;
use Symfony\Component\Messenger\Stamp\ReceivedStamp;
use Symfony\Component\Messenger\Stamp\RedeliveryStamp;
use Symfony\Component\Uid\Factory\UuidFactory;

/**
 * Makes every consumer of the default bus idempotent.
 *
 * Delivery is at least once, so a message can reach a consumer again after a
 * retry, a redelivery or a manual redrive. A message that is dispatched gets a
 * stable key: its own idempotency key, or a stamp that travels with every
 * redelivery. A received message runs through IdempotentMessageGuard, which
 * claims the key, skips a processed message, reschedules a message that another
 * worker holds and releases a failed one. A message that guards itself, because
 * its handler acknowledges later, is not guarded here. When it is received with a
 * RedeliveryStamp, the stamp is remembered for the message object, which is the one its
 * handler receives, so the handler can reschedule it through BusyMessageRescheduler without
 * losing the retry count.
 *
 * A message that another worker holds is not failed, so it does not spend the retry budget of
 * its transport. BusyMessageRescheduler dispatches it again with a delay of the lease and the
 * stamps that keep its key and its retry count, and the current delivery is acknowledged.
 */
final readonly class IdempotentMessageMiddleware implements MiddlewareInterface
{
    public function __construct(
        private IdempotentMessageGuard $guard,
        private UuidFactory $uuidFactory,
        private BusyMessageRescheduler $rescheduler
    ) {
    }

    #[\Override]
    public function handle(Envelope $envelope, StackInterface $stack): Envelope
    {
        if ($envelope->getMessage() instanceof SelfGuardedMessageInterface) {
            return $stack->next()->handle($this->remembered($envelope), $stack);
        }

        if ($envelope->last(ReceivedStamp::class) === null) {
            return $stack->next()->handle($this->withKey($envelope), $stack);
        }

        $messageId = $this->messageId($envelope);

        if ($messageId === null) {
            return $stack->next()->handle($envelope, $stack);
        }

        return $this->handleOnce($envelope, $stack, $messageId);
    }

    private function handleOnce(
        Envelope $envelope,
        StackInterface $stack,
        string $messageId
    ): Envelope {
        $result = $envelope;

        $outcome = $this->guard->run(
            $envelope->getMessage()::class,
            $messageId,
            static function () use ($stack, $envelope, &$result): void {
                $result = $stack->next()->handle($envelope, $stack);
            }
        );

        if ($outcome === GuardOutcome::Busy) {
            $this->reschedule($envelope);
        }

        return $result;
    }

    private function reschedule(Envelope $envelope): void
    {
        $stamps = array_filter([
            $envelope->last(IdempotencyStamp::class),
            $envelope->last(RedeliveryStamp::class),
        ]);

        $this->rescheduler->reschedule($envelope->getMessage(), ...$stamps);
    }

    private function remembered(Envelope $envelope): Envelope
    {
        $redelivery = $envelope->last(RedeliveryStamp::class);

        if ($redelivery !== null && $envelope->last(ReceivedStamp::class) !== null) {
            $this->rescheduler->remember($envelope->getMessage(), $redelivery);
        }

        return $envelope;
    }

    private function withKey(Envelope $envelope): Envelope
    {
        if (
            $envelope->getMessage() instanceof IdempotentMessageInterface
            || $envelope->last(IdempotencyStamp::class) !== null
        ) {
            return $envelope;
        }

        return $envelope->with(new IdempotencyStamp((string) $this->uuidFactory->create()));
    }

    private function messageId(Envelope $envelope): ?string
    {
        $message = $envelope->getMessage();

        if ($message instanceof IdempotentMessageInterface) {
            return $message->idempotencyKey();
        }

        return $envelope->last(IdempotencyStamp::class)?->key;
    }
}
