<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Adapter;

use App\Shared\Domain\Entity\ProcessedMessage;
use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use DateTimeImmutable;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\Bundle\MongoDBBundle\Repository\ServiceDocumentRepository;
use Doctrine\ODM\MongoDB\DocumentManager;
use InvalidArgumentException;
use Throwable;

/**
 * Keeps the processed message keys in MongoDB.
 *
 * The key is the document id, so a unique index rejects a second record of the
 * same message; a consumer that loses that race treats it as already recorded.
 * A TTL index removes the record once it expires.
 *
 * @extends ServiceDocumentRepository<ProcessedMessage>
 */
final class MongoDBProcessedMessageRepository extends ServiceDocumentRepository implements
    ProcessedMessageRepositoryInterface
{
    private const DUPLICATE_KEY_ERROR_CODE = 11000;

    public function __construct(
        private readonly DocumentManager $documentManager,
        ManagerRegistry $registry,
        private readonly int $ttlSeconds,
    ) {
        if ($ttlSeconds <= 0) {
            throw new InvalidArgumentException(
                'Processed message TTL must be greater than zero.'
            );
        }

        parent::__construct($registry, ProcessedMessage::class);
    }

    #[\Override]
    public function hasProcessed(string $messageType, string $messageId): bool
    {
        $count = $this->createQueryBuilder()
            ->field('id')->equals($this->recordId($messageType, $messageId))
            ->count()
            ->getQuery()
            ->execute();

        return $count > 0;
    }

    #[\Override]
    public function markProcessed(string $messageType, string $messageId): void
    {
        $processedAt = new DateTimeImmutable();
        $record = new ProcessedMessage(
            $this->recordId($messageType, $messageId),
            $processedAt,
            $processedAt->modify(sprintf('+%d seconds', $this->ttlSeconds))
        );

        try {
            $this->documentManager->persist($record);
            $this->documentManager->flush();
        } catch (Throwable $error) {
            $this->rethrowUnlessDuplicateKey($error);
        } finally {
            $this->documentManager->detach($record);
        }
    }

    private function recordId(string $messageType, string $messageId): string
    {
        return sprintf('%s:%s', $messageType, $messageId);
    }

    private function rethrowUnlessDuplicateKey(Throwable $error): void
    {
        if (
            $error->getCode() !== self::DUPLICATE_KEY_ERROR_CODE
            && !str_contains($error->getMessage(), 'E11000')
        ) {
            throw $error;
        }
    }
}
