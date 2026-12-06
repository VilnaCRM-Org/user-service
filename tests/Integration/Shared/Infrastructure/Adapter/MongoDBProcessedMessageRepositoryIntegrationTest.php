<?php

declare(strict_types=1);

namespace App\Tests\Integration\Shared\Infrastructure\Adapter;

use App\Shared\Application\Bus\Guard\IdempotentMessageGuard;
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
        self::assertSame(ClaimResult::Claimed, $this->repository->claim('Type', $this->messageId));
        self::assertSame(ClaimResult::Busy, $this->repository->claim('Type', $this->messageId));
        self::assertSame(ClaimResult::Claimed, $this->repository->claim('Other', $this->messageId));

        $this->repository->complete('Type', $this->messageId);

        self::assertSame(
            ClaimResult::AlreadyProcessed,
            $this->repository->claim('Type', $this->messageId)
        );
        self::assertSame(1, $this->collection()->countDocuments($this->idFilter('Type')));
    }

    public function testAReleasedClaimCanBeTakenAgainButADoneRecordCannotBeReleased(): void
    {
        $this->repository->claim('Type', $this->messageId);
        $this->repository->release('Type', $this->messageId);

        self::assertSame(ClaimResult::Claimed, $this->repository->claim('Type', $this->messageId));

        $this->repository->complete('Type', $this->messageId);
        $this->repository->release('Type', $this->messageId);

        self::assertSame(
            ClaimResult::AlreadyProcessed,
            $this->repository->claim('Type', $this->messageId)
        );
    }

    public function testAnExpiredLeaseIsTakenOverAtomically(): void
    {
        $this->repository->claim('Type', $this->messageId);
        $this->collection()->updateOne(
            $this->idFilter('Type'),
            [
                '$set' => [
                    'expires_at' => new UTCDateTime(new DateTimeImmutable('-1 minute')),
                ],
            ]
        );

        self::assertSame(ClaimResult::Claimed, $this->repository->claim('Type', $this->messageId));
        self::assertSame(ClaimResult::Busy, $this->repository->claim('Type', $this->messageId));
    }

    public function testCompletionExtendsTheExpiryToTheRetentionPeriod(): void
    {
        $this->repository->claim('Type', $this->messageId);
        $this->repository->complete('Type', $this->messageId);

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
            $this->repository->claim(IdempotentTestMessage::class, $this->messageId)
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
        );
    }

    private function busWithHandler(callable $handler): MessageBus
    {
        return new MessageBus([
            new IdempotentMessageMiddleware(
                new IdempotentMessageGuard($this->repository, new NullLogger()),
                new UuidFactory()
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
