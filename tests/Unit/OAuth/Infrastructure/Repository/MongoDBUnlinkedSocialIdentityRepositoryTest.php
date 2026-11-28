<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\Repository;

use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Infrastructure\Repository\MongoDBUnlinkedSocialIdentityRepository;
use App\Tests\Unit\UnitTestCase;
use DateTimeImmutable;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\ODM\MongoDB\DocumentManager;
use PHPUnit\Framework\MockObject\MockObject;
use RuntimeException;

final class MongoDBUnlinkedSocialIdentityRepositoryTest extends UnitTestCase
{
    private DocumentManager&MockObject $documentManager;
    private ManagerRegistry&MockObject $registry;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->documentManager = $this->createMock(DocumentManager::class);
        $this->registry = $this->createMock(ManagerRegistry::class);
        $this->registry->method('getManagerForClass')
            ->willReturn($this->documentManager);
    }

    public function testSavePersistsAndFlushes(): void
    {
        $tombstone = $this->createTombstone();

        $this->documentManager->expects($this->once())
            ->method('persist')
            ->with($tombstone);
        $this->documentManager->expects($this->once())
            ->method('flush');

        $this->createRepository()->save($tombstone);
    }

    public function testSaveIsAnUpsertWhenTheTombstoneAlreadyExists(): void
    {
        $tombstone = $this->createTombstone();
        $this->documentManager->method('flush')->willThrowException(
            new RuntimeException('E11000 duplicate key error collection: social_identity_unlinks')
        );
        $this->documentManager->expects($this->once())->method('detach')->with($tombstone);

        $this->createRepository()->save($tombstone);
    }

    public function testSaveTreatsTheMongoDuplicateKeyCodeAsAnUpsertToo(): void
    {
        $this->documentManager->method('flush')
            ->willThrowException(new RuntimeException('write failed', 11000));

        $this->createRepository()->save($this->createTombstone());
        $this->addToAssertionCount(1);
    }

    public function testSaveRethrowsOtherFailures(): void
    {
        $this->documentManager->method('flush')
            ->willThrowException(new RuntimeException('connection lost'));

        $this->expectException(RuntimeException::class);

        $this->createRepository()->save($this->createTombstone());
    }

    public function testDeleteRemovesAndFlushes(): void
    {
        $tombstone = $this->createTombstone();

        $this->documentManager->expects($this->once())
            ->method('remove')
            ->with($tombstone);
        $this->documentManager->expects($this->once())
            ->method('flush');

        $this->createRepository()->delete($tombstone);
    }

    public function testFindByUserAndProviderAccountQueriesAllThreeKeys(): void
    {
        $userId = $this->faker->uuid();
        $providerId = $this->faker->numerify('######');
        $expected = $this->createTombstone();
        $repository = $this->createRepositoryFinding($expected, [
            'userId' => $userId,
            'provider' => 'github',
            'providerId' => $providerId,
        ]);

        $this->assertSame(
            $expected,
            $repository->findByUserAndProviderAccount(
                $userId,
                OAuthProvider::fromString('github'),
                $providerId
            )
        );
    }

    /**
     * @param array<string, string> $criteria
     */
    private function createRepositoryFinding(
        UnlinkedSocialIdentity $found,
        array $criteria,
    ): MongoDBUnlinkedSocialIdentityRepository {
        $repository = $this->getMockBuilder(
            MongoDBUnlinkedSocialIdentityRepository::class
        )
            ->setConstructorArgs([$this->documentManager, $this->registry])
            ->onlyMethods(['findOneBy'])
            ->getMock();
        $repository->expects($this->once())
            ->method('findOneBy')
            ->with($criteria)
            ->willReturn($found);

        return $repository;
    }

    private function createRepository(): MongoDBUnlinkedSocialIdentityRepository
    {
        return new MongoDBUnlinkedSocialIdentityRepository(
            $this->documentManager,
            $this->registry,
        );
    }

    private function createTombstone(): UnlinkedSocialIdentity
    {
        return new UnlinkedSocialIdentity(
            $this->faker->uuid(),
            OAuthProvider::fromString('github'),
            $this->faker->numerify('######'),
            $this->faker->uuid(),
            new DateTimeImmutable(),
        );
    }
}
