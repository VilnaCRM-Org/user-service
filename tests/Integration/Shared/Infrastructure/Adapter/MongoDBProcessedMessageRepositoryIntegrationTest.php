<?php

declare(strict_types=1);

namespace App\Tests\Integration\Shared\Infrastructure\Adapter;

use App\Shared\Domain\Entity\ProcessedMessage;
use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Shared\Infrastructure\Bus\Event\Async\DomainEventEnvelope;
use App\Tests\Integration\Shared\SharedIntegrationTestCase;
use App\Tests\Unit\Shared\Infrastructure\Bus\Event\Async\Stub\TestDomainEvent;
use Doctrine\ODM\MongoDB\DocumentManager;
use MongoDB\BSON\UTCDateTime;
use MongoDB\Collection;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\MessageBusInterface;
use Symfony\Component\Messenger\Stamp\ReceivedStamp;

final class MongoDBProcessedMessageRepositoryIntegrationTest extends SharedIntegrationTestCase
{
    private ProcessedMessageRepositoryInterface $repository;
    private DocumentManager $documentManager;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->repository = $this->container->get(ProcessedMessageRepositoryInterface::class);
        $this->documentManager = $this->container->get(DocumentManager::class);
    }

    public function testAMessageIsUnknownUntilItIsMarkedAndRecordingTwiceIsSafe(): void
    {
        $messageId = $this->faker->uuid();

        self::assertFalse($this->repository->hasProcessed('Type', $messageId));

        $this->repository->markProcessed('Type', $messageId);
        $this->repository->markProcessed('Type', $messageId);

        self::assertTrue($this->repository->hasProcessed('Type', $messageId));
        self::assertFalse($this->repository->hasProcessed('OtherType', $messageId));
        self::assertSame(1, $this->collection()->countDocuments(['_id' => 'Type:' . $messageId]));
    }

    public function testTheRecordExpiresAfterTheConfiguredTtl(): void
    {
        $messageId = $this->faker->uuid();
        $this->repository->markProcessed('Type', $messageId);

        $document = $this->collection()->findOne(['_id' => 'Type:' . $messageId]);

        self::assertNotNull($document);
        self::assertInstanceOf(UTCDateTime::class, $document['processed_at']);
        self::assertInstanceOf(UTCDateTime::class, $document['expires_at']);
        self::assertSame(
            604800,
            intdiv($document['expires_at']->toDateTime()->getTimestamp()
                - $document['processed_at']->toDateTime()->getTimestamp(), 1)
        );
    }

    public function testATtlIndexRemovesExpiredRecords(): void
    {
        $indexes = [];

        foreach ($this->collection()->listIndexes() as $index) {
            $indexes[$index->getName()] = $index;
        }

        self::assertArrayHasKey('expires_at_1', $indexes);
        self::assertSame(0, $indexes['expires_at_1']['expireAfterSeconds']);
    }

    public function testADomainEventDeliveredTwiceThroughTheBusIsRecordedOnce(): void
    {
        $eventId = $this->faker->uuid();
        $envelope = DomainEventEnvelope::fromEvent(
            new TestDomainEvent(aggregateId: $this->faker->uuid(), eventId: $eventId)
        );
        $bus = $this->container->get(MessageBusInterface::class);

        $bus->dispatch(new Envelope($envelope, [new ReceivedStamp('domain-events')]));
        self::assertTrue($this->repository->hasProcessed(DomainEventEnvelope::class, $eventId));

        $bus->dispatch(new Envelope($envelope, [new ReceivedStamp('domain-events')]));

        $recordId = DomainEventEnvelope::class . ':' . $eventId;

        self::assertSame(1, $this->collection()->countDocuments(['_id' => $recordId]));
    }

    private function collection(): Collection
    {
        return $this->documentManager->getDocumentCollection(ProcessedMessage::class);
    }
}
