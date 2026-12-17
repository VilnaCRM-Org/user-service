<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Repository;

use App\User\Domain\Entity\PasskeyCredential;
use App\User\Infrastructure\Repository\MongoDBPasskeyCredentialRepository;
use App\User\Infrastructure\Repository\MongoDBWriteResultCounter;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\ODM\MongoDB\DocumentManager;
use Doctrine\ODM\MongoDB\Query\Builder;
use Doctrine\ODM\MongoDB\Query\Query;
use PHPUnit\Framework\MockObject\MockObject;

final class MongoDBPasskeyCredentialRepositoryDeleteTest extends MongoDBRepositoryTestCase
{
    private DocumentManager&MockObject $documentManager;
    private ManagerRegistry&MockObject $registry;
    private Builder&MockObject $queryBuilder;
    private Query&MockObject $query;
    private MongoDBPasskeyCredentialRepository $repository;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->documentManager = $this->createMock(DocumentManager::class);
        $this->registry = $this->createMock(ManagerRegistry::class);
        $this->registry->method('getManagerForClass')->willReturn($this->documentManager);
        $this->queryBuilder = $this->createMock(Builder::class);
        $this->query = $this->createMock(Query::class);
        $this->repository = $this->createRepositoryMockWithQueryBuilder(
            MongoDBPasskeyCredentialRepository::class,
            [$this->documentManager, $this->registry, new MongoDBWriteResultCounter()],
            $this->queryBuilder
        );
    }

    public function testDeleteByUserIdRemovesCredentialsOfTheUser(): void
    {
        $userId = $this->faker->uuid();
        $this->queryBuilder->expects($this->once())->method('remove')->willReturnSelf();
        $this->queryBuilder->expects($this->once())
            ->method('field')
            ->with('userId')
            ->willReturnSelf();
        $this->queryBuilder->expects($this->once())
            ->method('equals')
            ->with($userId)
            ->willReturnSelf();
        $this->queryBuilder->expects($this->once())
            ->method('getQuery')
            ->willReturn($this->query);
        $this->query->expects($this->once())->method('execute');

        $this->repository->deleteByUserId($userId);
    }

    public function testDeleteByUserIdClearsManagedCredentials(): void
    {
        $this->queryBuilder->method('remove')->willReturnSelf();
        $this->queryBuilder->method('field')->willReturnSelf();
        $this->queryBuilder->method('equals')->willReturnSelf();
        $this->queryBuilder->method('getQuery')->willReturn($this->query);
        $this->documentManager->expects($this->once())
            ->method('clear')
            ->with(PasskeyCredential::class);

        $this->repository->deleteByUserId($this->faker->uuid());
    }
}
