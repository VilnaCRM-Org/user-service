<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Adapter;

use App\Shared\Domain\Entity\ProcessedMessage;
use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Shared\Domain\ValueObject\Claim;
use App\Shared\Domain\ValueObject\ClaimResult;
use DateTimeImmutable;
use Doctrine\ODM\MongoDB\DocumentManager;
use Doctrine\ODM\MongoDB\Types\Type;
use InvalidArgumentException;
use Symfony\Component\Uid\Uuid;
use Throwable;

/**
 * Keeps the processed message claims in MongoDB.
 *
 * The document id is "messageType:messageKey", and the unique `_id` index is
 * the only unique index of the collection. A claim is an insert, so exactly
 * one of two concurrent workers wins it. A claim that is still "processing"
 * after its lease can be taken over atomically. Every claim writes a unique token,
 * and complete and release match it, so a worker whose lease was taken over cannot
 * settle the claim of the worker that took it over. The TTL index on `expires_at`
 * removes stale leases and old processed records alike.
 */
final readonly class MongoDBProcessedMessageRepository implements
    ProcessedMessageRepositoryInterface
{
    private const DUPLICATE_KEY_ERROR_CODE = 11000;

    public function __construct(
        private DocumentManager $documentManager,
        private int $ttlSeconds,
        private int $leaseSeconds,
    ) {
        if ($ttlSeconds <= 0) {
            throw new InvalidArgumentException(
                'Processed message TTL must be greater than zero.'
            );
        }

        if ($leaseSeconds <= 0) {
            throw new InvalidArgumentException(
                'Processed message lease must be greater than zero.'
            );
        }
    }

    #[\Override]
    public function claim(string $messageType, string $messageId): Claim
    {
        $token = Uuid::v4()->toRfc4122();
        $recordId = $this->recordId($messageType, $messageId);
        $collection = $this->documentManager->getDocumentCollection(ProcessedMessage::class);

        try {
            $collection->insertOne([
                '_id' => $recordId,
                'status' => ProcessedMessage::STATUS_PROCESSING,
                'token' => $token,
                'expires_at' => $this->expiresIn($this->leaseSeconds),
            ]);

            return new Claim(ClaimResult::Claimed, $token);
        } catch (Throwable $error) {
            $this->rethrowUnlessDuplicateClaim($error);
        }

        return $this->resolveExistingClaim($recordId, $token);
    }

    #[\Override]
    public function complete(string $messageType, string $messageId, string $token): void
    {
        $collection = $this->documentManager->getDocumentCollection(ProcessedMessage::class);

        $collection->updateOne(
            [
                '_id' => $this->recordId($messageType, $messageId),
                'status' => ProcessedMessage::STATUS_PROCESSING,
                'token' => $token,
            ],
            [
                '$set' => [
                    'status' => ProcessedMessage::STATUS_DONE,
                    'expires_at' => $this->expiresIn($this->ttlSeconds),
                ],
            ]
        );
    }

    #[\Override]
    public function release(string $messageType, string $messageId, string $token): void
    {
        $collection = $this->documentManager->getDocumentCollection(ProcessedMessage::class);

        $collection->deleteOne([
            '_id' => $this->recordId($messageType, $messageId),
            'status' => ProcessedMessage::STATUS_PROCESSING,
            'token' => $token,
        ]);
    }

    private function resolveExistingClaim(string $recordId, string $token): Claim
    {
        if ($this->takeOverExpiredLease($recordId, $token)) {
            return new Claim(ClaimResult::Claimed, $token);
        }

        return new Claim($this->isDone($recordId)
            ? ClaimResult::AlreadyProcessed
            : ClaimResult::Busy);
    }

    private function takeOverExpiredLease(string $recordId, string $token): bool
    {
        $collection = $this->documentManager->getDocumentCollection(ProcessedMessage::class);

        return $collection->findOneAndUpdate(
            [
                '_id' => $recordId,
                'status' => ProcessedMessage::STATUS_PROCESSING,
                'expires_at' => ['$lt' => $this->expiresIn(0)],
            ],
            [
                '$set' => [
                    'token' => $token,
                    'expires_at' => $this->expiresIn($this->leaseSeconds),
                ],
            ]
        ) !== null;
    }

    private function isDone(string $recordId): bool
    {
        $collection = $this->documentManager->getDocumentCollection(ProcessedMessage::class);

        return $collection->countDocuments([
            '_id' => $recordId,
            'status' => ProcessedMessage::STATUS_DONE,
        ]) > 0;
    }

    private function recordId(string $messageType, string $messageId): string
    {
        return sprintf('%s:%s', $messageType, $messageId);
    }

    private function expiresIn(int $seconds): mixed
    {
        return Type::getType(Type::DATE_IMMUTABLE)->convertToDatabaseValue(
            (new DateTimeImmutable())->modify(sprintf('+%d seconds', $seconds))
        );
    }

    private function rethrowUnlessDuplicateClaim(Throwable $error): void
    {
        if (
            $error->getCode() !== self::DUPLICATE_KEY_ERROR_CODE
            && !str_contains($error->getMessage(), 'E11000')
        ) {
            throw $error;
        }
    }
}
