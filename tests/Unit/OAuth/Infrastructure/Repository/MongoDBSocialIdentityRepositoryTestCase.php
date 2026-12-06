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

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->documentManager = $this->createMock(DocumentManager::class);
        $this->registry = $this->createMock(ManagerRegistry::class);
        $this->registry->method('getManagerForClass')
            ->with($this->documentClass())
            ->willReturn($this->documentManager);
    }

    final public function testDeleteRemovesAndThenFlushes(): void
    {
        $entity = $this->createEntity();
        $calls = [];

        $this->documentManager->expects($this->once())
            ->method('remove')
            ->with($entity)
            ->willReturnCallback(static function () use (&$calls): void {
                $calls[] = 'remove';
            });
        $this->documentManager->expects($this->once())
            ->method('flush')
            ->willReturnCallback(static function () use (&$calls): void {
                $calls[] = 'flush';
            });

        $this->deleteWithRepository($entity);

        $this->assertSame(['remove', 'flush'], $calls);
    }

    /**
     * @return class-string
     */
    abstract protected function documentClass(): string;

    abstract protected function createEntity(): object;

    abstract protected function deleteWithRepository(object $entity): void;

    /**
     * @template T of object
     *
     * @param class-string<T> $repositoryClass
     * @param array<string, string> $criteria
     *
     * @return T&MockObject
     */
    final protected function createRepositoryFindingOne(
        string $repositoryClass,
        array $criteria,
        object $found,
    ): object {
        $repository = $this->getMockBuilder($repositoryClass)
            ->setConstructorArgs([$this->documentManager, $this->registry])
            ->onlyMethods(['findOneBy'])
            ->getMock();
        $repository->expects($this->once())
            ->method('findOneBy')
            ->with($criteria)
            ->willReturn($found);

        return $repository;
    }
}
