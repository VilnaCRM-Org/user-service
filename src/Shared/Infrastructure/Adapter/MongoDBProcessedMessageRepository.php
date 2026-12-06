<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Adapter;

use App\Shared\Domain\Entity\ProcessedMessage;
use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Shared\Domain\ValueObject\ClaimResult;
use DateTimeImmutable;
use Doctrine\ODM\MongoDB\DocumentManager;
use Doctrine\ODM\MongoDB\Types\Type;
use InvalidArgumentException;
use Throwable;

/**
 * Keeps the processed message claims in MongoDB.
 *
 * The document id is "messageType:messageKey", and the unique `_id` index is
 * the only unique index of the collection. A claim is an insert, so exactly
 * one of two concurrent workers wins it. A claim that is still "processing"
 * after its lease can be taken over atomically. The TTL index on `expires_at`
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
    public function claim(string $messageType, string $messageId): ClaimResult
    {
        $recordId = $this->recordId($messageType, $messageId);
        $collection = $this->documentManager->getDocumentCollection(ProcessedMessage::class);

        try {
            $collection->insertOne([
                '_id' => $recordId,
                'status' => ProcessedMessage::STATUS_PROCESSING,
                'expires_at' => $this->expiresIn($this->leaseSeconds),
            ]);

            return ClaimResult::Claimed;
        } catch (Throwable $error) {
            $this->rethrowUnlessDuplicateClaim($error);
        }

        return $this->resolveExistingClaim($recordId);
    }

    #[\Override]
    public function complete(string $messageType, string $messageId): void
    {
        $collection = $this->documentManager->getDocumentCollection(ProcessedMessage::class);

        $collection->updateOne(
            [
                '_id' => $this->recordId($messageType, $messageId),
                'status' => ProcessedMessage::STATUS_PROCESSING,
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
    public function release(string $messageType, string $messageId): void
    {
        $collection = $this->documentManager->getDocumentCollection(ProcessedMessage::class);

        $collection->deleteOne([
            '_id' => $this->recordId($messageType, $messageId),
            'status' => ProcessedMessage::STATUS_PROCESSING,
        ]);
    }

    private function resolveExistingClaim(string $recordId): ClaimResult
    {
        $collection = $this->documentManager->getDocumentCollection(ProcessedMessage::class);
        $takenOver = $collection->findOneAndUpdate(
            [
                '_id' => $recordId,
                'status' => ProcessedMessage::STATUS_PROCESSING,
                'expires_at' => ['$lt' => $this->expiresIn(0)],
            ],
            [
                '$set' => ['expires_at' => $this->expiresIn($this->leaseSeconds)],
            ]
        );

        if ($takenOver !== null) {
            return ClaimResult::Claimed;
        }

        $done = $collection->countDocuments([
            '_id' => $recordId,
            'status' => ProcessedMessage::STATUS_DONE,
        ]);

        return $done > 0 ? ClaimResult::AlreadyProcessed : ClaimResult::Busy;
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
