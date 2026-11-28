<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Repository;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Infrastructure\Repository\MongoDBEmailChangeRequestRepository;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\ODM\MongoDB\DocumentManager;
use Doctrine\ODM\MongoDB\Query\Builder;
use Doctrine\ODM\MongoDB\Query\Query;
use PHPUnit\Framework\MockObject\MockObject;

final class MongoDBEmailChangeRequestRepositoryTest extends UnitTestCase
{
    private DocumentManager&MockObject $documentManager;
    private ManagerRegistry&MockObject $registry;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->documentManager = $this->createMock(DocumentManager::class);
        $this->registry = $this->createMock(ManagerRegistry::class);
        $this->registry->method('getManagerForClass')->willReturn($this->documentManager);
    }

    public function testSavePersistsAndFlushes(): void
    {
        $request = $this->createRequest();
        $this->documentManager->expects($this->once())->method('persist')->with($request);
        $this->documentManager->expects($this->once())->method('flush');

        $this->createRepository()->save($request);
    }

    public function testFindByConfirmationTokenQueriesByHashNotPlaintext(): void
    {
        $token = $this->faker->sha256();
        $request = $this->createRequest();
        $repository = $this->createRepository(['findOneBy']);
        $repository->expects($this->once())
            ->method('findOneBy')
            ->with(['confirmationTokenHash' => hash('sha256', $token)])
            ->willReturn($request);

        $this->assertSame($request, $repository->findByConfirmationToken($token));
    }

    public function testFindByCancellationTokenQueriesByHashNotPlaintext(): void
    {
        $token = $this->faker->sha256();
        $repository = $this->createRepository(['findOneBy']);
        $repository->expects($this->once())
            ->method('findOneBy')
            ->with(['cancellationTokenHash' => hash('sha256', $token)])
            ->willReturn(null);

        $this->assertNull($repository->findByCancellationToken($token));
    }

    public function testFindByUserIdReturnsTheNewestRequest(): void
    {
        $userId = $this->faker->uuid();
        $request = $this->createRequest();
        $repository = $this->createRepository(['findOneBy']);
        $repository->expects($this->once())
            ->method('findOneBy')
            ->with(['userID' => $userId], ['createdAt' => 'DESC'])
            ->willReturn($request);

        $this->assertSame($request, $repository->findByUserId($userId));
    }

    public function testDeleteByUserIdRemovesEveryRequestOfTheUser(): void
    {
        $userId = $this->faker->uuid();
        $query = $this->createMock(Query::class);
        $query->expects($this->once())->method('execute');
        $builder = $this->createMock(Builder::class);
        $builder->expects($this->once())->method('remove')->willReturnSelf();
        $builder->expects($this->once())->method('field')->with('userID')->willReturnSelf();
        $builder->expects($this->once())->method('equals')->with($userId)->willReturnSelf();
        $builder->expects($this->once())->method('getQuery')->willReturn($query);
        $repository = $this->createRepository(['createQueryBuilder']);
        $repository->expects($this->once())->method('createQueryBuilder')->willReturn($builder);

        $repository->deleteByUserId($userId);
    }

    /**
     * @param list<non-empty-string> $methods
     */
    private function createRepository(array $methods = []): MongoDBEmailChangeRequestRepository&MockObject
    {
        return $this->getMockBuilder(MongoDBEmailChangeRequestRepository::class)
            ->setConstructorArgs([$this->documentManager, $this->registry])
            ->onlyMethods($methods)
            ->getMock();
    }

    private function createRequest(): EmailChangeRequest
    {
        $now = new \DateTimeImmutable();

        return new EmailChangeRequest('c', 'x', 'u', 'o@example.com', 'n@example.com', $now, $now);
    }
}
