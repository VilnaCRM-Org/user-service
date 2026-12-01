<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\Repository;

use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Infrastructure\Repository\MongoDBUnlinkedSocialIdentityRepository;
use DateTimeImmutable;
use RuntimeException;

final class MongoDBUnlinkedSocialIdentityRepositoryTest extends
    MongoDBSocialIdentityRepositoryTestCase
{
    private const UNIQUE_INDEX = 'user_id_1_provider_1_provider_id_1';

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
        $this->documentManager->method('flush')->willThrowException(new RuntimeException(
            'E11000 duplicate key error collection: social_identity_unlinks index: '
            . self::UNIQUE_INDEX . ' dup key'
        ));
        $this->documentManager->expects($this->once())->method('detach')->with($tombstone);

        $this->createRepository()->save($tombstone);
    }

    public function testSaveRethrowsADuplicateKeyOfAnotherIndex(): void
    {
        $tombstone = $this->createTombstone();
        $this->documentManager->method('flush')->willThrowException(
            new RuntimeException('E11000 duplicate key error index: _id_ dup key', 11000)
        );
        $this->documentManager->expects($this->once())->method('detach')->with($tombstone);

        $this->expectException(RuntimeException::class);

        $this->createRepository()->save($tombstone);
    }

    public function testSaveRethrowsOtherFailuresAfterDetaching(): void
    {
        $tombstone = $this->createTombstone();
        $this->documentManager->method('flush')
            ->willThrowException(new RuntimeException('connection lost'));
        $this->documentManager->expects($this->once())->method('detach')->with($tombstone);

        $this->expectException(RuntimeException::class);

        $this->createRepository()->save($tombstone);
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

    #[\Override]
    protected function documentClass(): string
    {
        return UnlinkedSocialIdentity::class;
    }

    #[\Override]
    protected function createEntity(): object
    {
        return $this->createTombstone();
    }

    #[\Override]
    protected function deleteWithRepository(object $entity): void
    {
        assert($entity instanceof UnlinkedSocialIdentity);
        $this->createRepository()->delete($entity);
    }

    /**
     * @param array<string, string> $criteria
     */
    private function createRepositoryFinding(
        UnlinkedSocialIdentity $found,
        array $criteria,
    ): MongoDBUnlinkedSocialIdentityRepository {
        return $this->createRepositoryFindingOne(
            MongoDBUnlinkedSocialIdentityRepository::class,
            $criteria,
            $found,
        );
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
