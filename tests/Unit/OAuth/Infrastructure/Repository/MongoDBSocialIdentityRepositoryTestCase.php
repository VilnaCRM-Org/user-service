<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\Repository;

use App\Tests\Unit\UnitTestCase;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\ODM\MongoDB\DocumentManager;
use PHPUnit\Framework\MockObject\MockObject;

abstract class MongoDBSocialIdentityRepositoryTestCase extends UnitTestCase
{
    protected DocumentManager&MockObject $documentManager;
    protected ManagerRegistry&MockObject $registry;

    abstract protected function createEntity(): object;

    abstract protected function deleteWithRepository(object $entity): void;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->documentManager = $this->createMock(DocumentManager::class);
        $this->registry = $this->createMock(ManagerRegistry::class);
        $this->registry->method('getManagerForClass')
            ->willReturn($this->documentManager);
    }

    final public function testDeleteRemovesAndFlushes(): void
    {
        $entity = $this->createEntity();

        $this->documentManager->expects($this->once())
            ->method('remove')
            ->with($entity);
        $this->documentManager->expects($this->once())
            ->method('flush');

        $this->deleteWithRepository($entity);
    }
}
