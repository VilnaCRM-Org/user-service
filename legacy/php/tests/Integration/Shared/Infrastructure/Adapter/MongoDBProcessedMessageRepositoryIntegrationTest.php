<?php

declare(strict_types=1);

namespace App\Tests\Integration\Shared\Infrastructure\Adapter;

use App\Shared\Application\Bus\Guard\BusyMessageRescheduler;
use App\Shared\Application\Bus\Guard\IdempotentMessageGuard;
use App\Shared\Application\Factory\DelayedEnvelopeFactory;
use App\Shared\Domain\Entity\ProcessedMessage;
use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Shared\Domain\ValueObject\ClaimResult;
use App\Shared\Infrastructure\Bus\Event\Async\DomainEventEnvelope;
use App\Shared\Infrastructure\Bus\Middleware\IdempotentMessageMiddleware;
use App\Tests\Integration\Shared\SharedIntegrationTestCase;
use App\Tests\Unit\Shared\Infrastructure\Bus\Event\Async\Stub\TestDomainEvent;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\IdempotentTestMessage;
use DateTimeImmutable;
use Doctrine\ODM\MongoDB\DocumentManager;
use MongoDB\BSON\UTCDateTime;
use MongoDB\Collection;
use Psr\Log\NullLogger;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Handler\HandlersLocator;
use Symfony\Component\Messenger\MessageBus;
use Symfony\Component\Messenger\MessageBusInterface;
use Symfony\Component\Messenger\Middleware\HandleMessageMiddleware;
use Symfony\Component\Messenger\Stamp\DelayStamp;
use Symfony\Component\Messenger\Stamp\ReceivedStamp;
use Symfony\Component\Uid\Factory\UuidFactory;

final class MongoDBProcessedMessageRepositoryIntegrationTest extends SharedIntegrationTestCase
{
    private ProcessedMessageRepositoryInterface $repository;
    private DocumentManager $documentManager;
    private string $messageId;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->repository = $this->container->get(ProcessedMessageRepositoryInterface::class);
        $this->documentManager = $this->container->get(DocumentManager::class);
        $this->messageId = $this->faker->uuid();
    }

    public function testAClaimIsExclusiveUntilItIsCompleted(): void
    {
        $claim = $this->repository->claim('Type', $this->messageId);
        self::assertSame(ClaimResult::Claimed, $claim->result);
        self::assertSame(ClaimResult::Busy, $this->claimResult('Type'));
        self::assertSame(ClaimResult::Claimed, $this->claimResult('Other'));

        $this->repository->complete('Type', $this->messageId, $claim->token);

        self::assertSame(
            ClaimResult::AlreadyProcessed,
            $this->claimResult('Type')
        );
        self::assertSame(1, $this->collection()->countDocuments($this->idFilter('Type')));
    }

    public function testAReleasedClaimCanBeTakenAgainButADoneRecordCannotBeReleased(): void
    {
        $first = $this->repository->claim('Type', $this->messageId);
        $this->repository->release('Type', $this->messageId, $first->token);

        $second = $this->repository->claim('Type', $this->messageId);
        self::assertSame(ClaimResult::Claimed, $second->result);

        $this->repository->complete('Type', $this->messageId, $second->token);
        $this->repository->release('Type', $this->messageId, $second->token);

        self::assertSame(
            ClaimResult::AlreadyProcessed,
            $this->claimResult('Type')
        );
    }

    public function testAnExpiredLeaseIsTakenOverAtomically(): void
    {
        $this->collection()->dropIndex('expires_at_1');

        try {
            $this->insertStaleProcessingLease('Type');
            $taken = $this->repository->claim('Type', $this->messageId);
            $document = $this->collection()->findOne($this->idFilter('Type'));
        } finally {
            $this->documentManager->getSchemaManager()
                ->ensureDocumentIndexes(ProcessedMessage::class);
        }

        self::assertSame(ClaimResult::Claimed, $taken->result);
        self::assertNotSame('stale-token', $taken->token);
        self::assertSame('stale', $document['fixture']);
        self::assertSame($taken->token, $document['token']);
        self::assertSame(ClaimResult::Busy, $this->claimResult('Type'));
    }

    public function testAClaimSucceedsWhenTheTtlMonitorRemovedTheExpiredLease(): void
    {
        $stale = $this->repository->claim('Type', $this->messageId);
        $this->collection()->deleteOne($this->idFilter('Type'));

        $claim = $this->repository->claim('Type', $this->messageId);

        self::assertSame(ClaimResult::Claimed, $claim->result);
        self::assertNotSame($stale->token, $claim->token);
    }

    public function testAStaleWorkerCannotSettleTheClaimOfTheWorkerThatTookOver(): void
    {
        $workerA = $this->repository->claim('Type', $this->messageId);
        $this->expireLease('Type');
        $workerB = $this->repository->claim('Type', $this->messageId);

        self::assertSame(ClaimResult::Claimed, $workerB->result);
        self::assertNotSame($workerA->token, $workerB->token);

        $this->repository->complete('Type', $this->messageId, $workerA->token);
        $this->repository->release('Type', $this->messageId, $workerA->token);

        $document = $this->collection()->findOne($this->idFilter('Type'));
        self::assertSame('processing', $document['status']);
        self::assertSame($workerB->token, $document['token']);

        $this->repository->complete('Type', $this->messageId, $workerB->token);

        self::assertSame('done', $this->collection()->findOne($this->idFilter('Type'))['status']);
    }

    public function testCompletionExtendsTheExpiryToTheRetentionPeriod(): void
    {
        $claim = $this->repository->claim('Type', $this->messageId);
        $this->repository->complete('Type', $this->messageId, $claim->token);

        $document = $this->collection()->findOne($this->idFilter('Type'));

        self::assertSame('done', $document['status']);
        self::assertGreaterThan(
            time() + 604000,
            $document['expires_at']->toDateTime()->getTimestamp()
        );
    }

    public function testExpiresAtHasTtlIndex(): void
    {
        $indexes = [];

        foreach ($this->collection()->listIndexes() as $index) {
            $indexes[$index->getName()] = $index;
        }

        self::assertArrayHasKey('expires_at_1', $indexes);
        self::assertSame(0, $indexes['expires_at_1']['expireAfterSeconds']);
    }

    public function testAMessageDeliveredTwiceHasOneSideEffect(): void
    {
        $sideEffects = 0;
        $bus = $this->busWithHandler(static function () use (&$sideEffects): void {
            ++$sideEffects;
        });
        $envelope = new Envelope(
            new IdempotentTestMessage($this->messageId),
            [new ReceivedStamp('async')]
        );

        $bus->dispatch($envelope);
        $bus->dispatch($envelope);

        self::assertSame(1, $sideEffects);
        self::assertSame(
            ClaimResult::AlreadyProcessed,
            $this->claimResult(IdempotentTestMessage::class)
        );
    }

    public function testADomainEventOnTheDefaultBusIsMarkedProcessed(): void
    {
        $envelope = DomainEventEnvelope::fromEvent(
            new TestDomainEvent(aggregateId: $this->faker->uuid(), eventId: $this->messageId)
        );
        $bus = $this->container->get(MessageBusInterface::class);

        $bus->dispatch(new Envelope($envelope, [new ReceivedStamp('domain-events')]));

        self::assertSame(
            ClaimResult::AlreadyProcessed,
            $this->repository->claim(DomainEventEnvelope::class, $envelope->idempotencyKey())
                ->result
        );
    }

    public function testABusyMessageIsRescheduledThroughTheDefaultBus(): void
    {
        $envelope = DomainEventEnvelope::fromEvent(
            new TestDomainEvent(aggregateId: $this->faker->uuid(), eventId: $this->messageId)
        );
        $this->repository->claim(DomainEventEnvelope::class, $envelope->idempotencyKey());
        $bus = $this->container->get(MessageBusInterface::class);

        $bus->dispatch(new Envelope($envelope, [new ReceivedStamp('domain-events')]));

        $sent = $this->container->get('messenger.transport.domain-events')->getSent();
        self::assertCount(1, $sent);
        self::assertEquals($envelope, $sent[0]->getMessage());
        self::assertSame(300000, $sent[0]->last(DelayStamp::class)?->getDelay());
    }

    private function claimResult(string $type): ClaimResult
    {
        return $this->repository->claim($type, $this->messageId)->result;
    }

    private function expireLease(string $type): void
    {
        $this->collection()->updateOne(
            $this->idFilter($type),
            [
                '$set' => [
                    'expires_at' => new UTCDateTime(new DateTimeImmutable('-1 minute')),
                ],
            ]
        );
    }

    private function insertStaleProcessingLease(string $type): void
    {
        $this->collection()->insertOne([
            '_id' => $type . ':' . $this->messageId,
            'status' => 'processing',
            'token' => 'stale-token',
            'expires_at' => new UTCDateTime(new DateTimeImmutable('-1 minute')),
            'fixture' => 'stale',
        ]);
    }

    private function busWithHandler(callable $handler): MessageBus
    {
        return new MessageBus([
            new IdempotentMessageMiddleware(
                new IdempotentMessageGuard($this->repository, new NullLogger()),
                new UuidFactory(),
                new BusyMessageRescheduler(
                    $this->container->get(MessageBusInterface::class),
                    new DelayedEnvelopeFactory(300)
                )
            ),
            new HandleMessageMiddleware(
                new HandlersLocator([IdempotentTestMessage::class => [$handler]])
            ),
        ]);
    }

    /**
     * @return array<string, string>
     */
    private function idFilter(string $type): array
    {
        return ['_id' => $type . ':' . $this->messageId];
    }

    private function collection(): Collection
    {
        return $this->documentManager->getDocumentCollection(ProcessedMessage::class);
    }
}
