<?php

declare(strict_types=1);

namespace App\Shared\Application\Bus\Guard;

use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Shared\Domain\ValueObject\ClaimResult;
use App\Shared\Domain\ValueObject\GuardOutcome;
use Psr\Log\LoggerInterface;
use Throwable;

/**
 * Runs the work of a message while a lease is active and, once it succeeded, at most once.
 *
 * A message that another worker holds is reported as busy, so the caller can reschedule it
 * without spending a retry. A failed message is released for a retry. A message whose
 * completion cannot be recorded stays claimed until its lease expires, then it is delivered
 * again, and repeated completion failures repeat the redelivery and its side effects.
 *
 * A claim is settled with its token, so a worker whose lease was taken over cannot complete or
 * release the claim of the new worker. The token fences only the claim record, not side
 * effects that a stalled worker already started, so the work must be idempotent beyond the
 * lease and the lease must be longer than the slowest work.
 */
final readonly class IdempotentMessageGuard
{
    public function __construct(
        private ProcessedMessageRepositoryInterface $processedMessages,
        private LoggerInterface $logger
    ) {
    }

    public function run(string $messageType, string $messageId, callable $work): GuardOutcome
    {
        $claim = $this->processedMessages->claim($messageType, $messageId);

        if ($claim->result !== ClaimResult::Claimed) {
            return $this->skip($claim->result, $messageType, $messageId);
        }

        $this->execute($messageType, $messageId, $claim->token, $work);

        return GuardOutcome::Processed;
    }

    private function skip(ClaimResult $result, string $messageType, string $messageId): GuardOutcome
    {
        $busy = $result === ClaimResult::Busy;

        $this->logger->info(
            $busy
                ? 'Deferred a message that another worker is processing'
                : 'Skipped a redelivered message that was already processed',
            ['message_type' => $messageType, 'message_id' => $messageId]
        );

        return $busy ? GuardOutcome::Busy : GuardOutcome::Skipped;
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
