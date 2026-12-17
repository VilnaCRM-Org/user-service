<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\Repository;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Infrastructure\Repository\MongoDBSocialIdentityRepository;
use DateTimeImmutable;

final class MongoDBSocialIdentityRepositoryTest extends
    MongoDBSocialIdentityRepositoryTestCase
{
    private MongoDBSocialIdentityRepository $repository;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->repository = new MongoDBSocialIdentityRepository(
            $this->documentManager,
            $this->registry,
        );
    }

    public function testSavePersistsAndFlushes(): void
    {
        $identity = $this->createSocialIdentity();

        $this->documentManager->expects($this->once())
            ->method('persist')
            ->with($identity);
        $this->documentManager->expects($this->once())
            ->method('flush');

        $this->repository->save($identity);
    }

    public function testFindByProviderAndProviderIdReturnsIdentity(): void
    {
        $provider = new OAuthProvider('github');
        $providerId = $this->faker->numerify('######');
        $expectedIdentity = $this->createSocialIdentity();
        $repository = $this->createRepositoryWithFindOneBy(
            ['provider' => (string) $provider, 'providerId' => $providerId],
            $expectedIdentity,
        );

        $result = $repository->findByProviderAndProviderId(
            $provider,
            $providerId,
        );

        $this->assertSame($expectedIdentity, $result);
    }

    public function testFindByUserIdAndProviderReturnsIdentity(): void
    {
        $userId = $this->faker->uuid();
        $provider = new OAuthProvider('google');
        $expectedIdentity = $this->createSocialIdentity();
        $repository = $this->createRepositoryWithFindOneBy(
            ['userId' => $userId, 'provider' => (string) $provider],
            $expectedIdentity,
        );

        $result = $repository->findByUserIdAndProvider($userId, $provider);

        $this->assertSame($expectedIdentity, $result);
    }

    #[\Override]
    protected function documentClass(): string
    {
        return SocialIdentity::class;
    }

    #[\Override]
    protected function createEntity(): object
    {
        return $this->createSocialIdentity();
    }

    #[\Override]
    protected function deleteWithRepository(object $entity): void
    {
        assert($entity instanceof SocialIdentity);
        $this->repository->delete($entity);
    }

    /**
     * @param array<string, string> $criteria
     */
    private function createRepositoryWithFindOneBy(
        array $criteria,
        SocialIdentity $returnValue,
    ): MongoDBSocialIdentityRepository {
        return $this->createRepositoryFindingOne(
            MongoDBSocialIdentityRepository::class,
            $criteria,
            $returnValue,
        );
    }

    private function createSocialIdentity(): SocialIdentity
    {
        return new SocialIdentity(
            $this->faker->uuid(),
            new OAuthProvider('github'),
            $this->faker->numerify('######'),
            $this->faker->uuid(),
            new DateTimeImmutable(),
        );
    }
}
