<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Middleware;

use App\Shared\Application\Bus\Idempotency\IdempotentMessageInterface;
use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Shared\Infrastructure\Bus\Stamp\IdempotencyStamp;
use Psr\Log\LoggerInterface;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Middleware\MiddlewareInterface;
use Symfony\Component\Messenger\Middleware\StackInterface;
use Symfony\Component\Messenger\Stamp\NoAutoAckStamp;
use Symfony\Component\Messenger\Stamp\ReceivedStamp;
use Symfony\Component\Uid\Factory\UuidFactory;

/**
 * Makes every consumer of the default bus idempotent.
 *
 * Delivery is at least once, so a message can reach a consumer again after a
 * retry, a redelivery or a manual redrive. A message that is dispatched gets a
 * stable key: its own idempotency key, or a stamp that travels with every
 * redelivery. A received message whose key is recorded is acknowledged without
 * running its handler; otherwise the key is recorded after the handler
 * succeeds, so a failed message is still retried. A handler that acknowledges
 * later (a batch handler) records its own messages.
 */
final readonly class IdempotentMessageMiddleware implements MiddlewareInterface
{
    public function __construct(
        private ProcessedMessageRepositoryInterface $processedMessages,
        private UuidFactory $uuidFactory,
        private LoggerInterface $logger
    ) {
    }

    #[\Override]
    public function handle(Envelope $envelope, StackInterface $stack): Envelope
    {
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
        $messageType = $envelope->getMessage()::class;

        if ($this->processedMessages->hasProcessed($messageType, $messageId)) {
            $this->logger->info('Skipped a redelivered message that was already processed', [
                'message_type' => $messageType,
                'message_id' => $messageId,
            ]);

            return $envelope;
        }

        $result = $stack->next()->handle($envelope, $stack);

        if ($result->last(NoAutoAckStamp::class) === null) {
            $this->recordProcessed($messageType, $messageId);
        }

        return $result;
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

    private function recordProcessed(string $messageType, string $messageId): void
    {
        try {
            $this->processedMessages->markProcessed($messageType, $messageId);
        } catch (\Throwable $exception) {
            $this->logger->warning('Failed to record a processed message', [
                'message_type' => $messageType,
                'message_id' => $messageId,
                'error' => $exception->getMessage(),
                'exception_class' => $exception::class,
            ]);
        }
    }
}
