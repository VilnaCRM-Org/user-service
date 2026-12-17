<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Infrastructure\Repository;

use App\Tests\Integration\User\UserIntegrationTestCase;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use DateTimeImmutable;
use Doctrine\ODM\MongoDB\DocumentManager;

final class MongoDBPasskeyCredentialRecordUsageIntegrationTest extends UserIntegrationTestCase
{
    private PasskeyCredentialRepositoryInterface $repository;
    private DocumentManager $documentManager;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->repository = $this->container->get(PasskeyCredentialRepositoryInterface::class);
        $this->documentManager = $this->container->get(DocumentManager::class);
    }

    public function testSecondConcurrentWriteCannotRollTheRecordBack(): void
    {
        $credential = $this->persistCredential('{"counter":1}');
        $this->documentManager->clear();
        $first = $this->repository->findByCredentialId($credential->getCredentialId());
        $this->documentManager->clear();
        $second = $this->repository->findByCredentialId($credential->getCredentialId());
        self::assertInstanceOf(PasskeyCredential::class, $first);
        self::assertInstanceOf(PasskeyCredential::class, $second);

        $first->markUsed('{"counter":2}', new DateTimeImmutable());
        $second->markUsed('{"counter":2,"other":true}', new DateTimeImmutable());

        self::assertTrue($this->repository->recordUsage($first, '{"counter":1}'));
        self::assertFalse($this->repository->recordUsage($second, '{"counter":1}'));

        $this->documentManager->clear();
        $stored = $this->repository->findByCredentialId($credential->getCredentialId());
        self::assertInstanceOf(PasskeyCredential::class, $stored);
        self::assertSame('{"counter":2}', $stored->getCredentialRecord());
    }

    public function testDeleteByUserIdRemovesOnlyThatUsersCredentials(): void
    {
        $userId = $this->faker->uuid();
        $first = $this->persistCredential('{"counter":1}', $userId);
        $second = $this->persistCredential('{"counter":1}', $userId);
        $other = $this->persistCredential('{"counter":1}');

        $this->repository->deleteByUserId($userId);

        $this->documentManager->clear();
        self::assertNull($this->repository->findByCredentialId($first->getCredentialId()));
        self::assertNull($this->repository->findByCredentialId($second->getCredentialId()));
        self::assertNotNull($this->repository->findByCredentialId($other->getCredentialId()));
        self::assertCount(0, $this->repository->findByUserId($userId));
    }

    private function persistCredential(string $record, ?string $userId = null): PasskeyCredential
    {
        $credential = new PasskeyCredential(
            $this->faker->uuid(),
            $userId ?? $this->faker->uuid(),
            $this->faker->sha256(),
            $record,
            $this->faker->word(),
            new DateTimeImmutable()
        );
        $this->repository->save($credential);

        return $credential;
    }
}
