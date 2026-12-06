<?php

declare(strict_types=1);

namespace App\Shared\Application\Bus\Guard;

use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Shared\Domain\ValueObject\ClaimResult;
use Psr\Log\LoggerInterface;
use Symfony\Component\Messenger\Exception\RecoverableMessageHandlingException;
use Throwable;

/**
 * Runs the work of a message at most once at a time and, once it succeeded, at most once.
 *
 * A message that is being processed elsewhere is retried later, a failed one is released
 * for a retry, and a message whose completion cannot be recorded stays claimed until its
 * lease expires, after which one repeat is possible. A claim is settled with its token, so a
 * worker whose lease was taken over cannot complete or release the claim of the new worker.
 */
final readonly class IdempotentMessageGuard
{
    public function __construct(
        private ProcessedMessageRepositoryInterface $processedMessages,
        private LoggerInterface $logger
    ) {
    }

    /**
     * @return bool false when the message was already processed and the work was skipped
     */
    public function run(string $messageType, string $messageId, callable $work): bool
    {
        $claim = $this->processedMessages->claim($messageType, $messageId);

        if ($claim->result === ClaimResult::AlreadyProcessed) {
            $this->logger->info('Skipped a redelivered message that was already processed', [
                'message_type' => $messageType,
                'message_id' => $messageId,
            ]);

            return false;
        }

        if ($claim->result === ClaimResult::Busy) {
            throw new RecoverableMessageHandlingException(
                'The message is being processed by another worker.'
            );
        }

        $this->execute($messageType, $messageId, $claim->token, $work);

        return true;
    }

    private function execute(
        string $messageType,
        string $messageId,
        string $token,
        callable $work
    ): void {
        try {
            $work();
        } catch (Throwable $error) {
            $this->settle(
                'release',
                fn () => $this->processedMessages->release($messageType, $messageId, $token),
                $messageType,
                $messageId
            );

            throw $error;
        }

        $this->settle(
            'complete',
            fn () => $this->processedMessages->complete($messageType, $messageId, $token),
            $messageType,
            $messageId
        );
    }

    private function settle(
        string $operation,
        \Closure $settlement,
        string $messageType,
        string $messageId
    ): void {
        try {
            $settlement();
        } catch (Throwable $exception) {
            $this->logger->warning('Failed to ' . $operation . ' a processed message', [
                'message_type' => $messageType,
                'message_id' => $messageId,
                'error' => $exception->getMessage(),
                'exception_class' => $exception::class,
            ]);
        }
    }
}
