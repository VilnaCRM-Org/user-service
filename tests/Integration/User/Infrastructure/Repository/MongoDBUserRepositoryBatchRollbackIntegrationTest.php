<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Infrastructure\Repository;

use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Integration\IntegrationTestCase;
use App\User\Domain\Collection\UserCollection;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\DuplicateEmailException;
use App\User\Domain\Factory\UserFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Repository\MongoDBUserRepository;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\ODM\MongoDB\DocumentManager;

final class MongoDBUserRepositoryBatchRollbackIntegrationTest extends IntegrationTestCase
{
    private const BATCH_SIZE = 2;

    /** @var list<string> */
    private array $createdEmails = [];

    #[\Override]
    protected function tearDown(): void
    {
        $this->documentManager()->getDocumentCollection(User::class)->deleteMany([
            'email' => ['$in' => $this->createdEmails],
        ]);
        $this->documentManager()->clear();

        parent::tearDown();
    }

    public function testAFailureMidBatchRemovesTheUsersAlreadyWritten(): void
    {
        $takenEmail = $this->faker->unique()->safeEmail();
        $existing = $this->user($takenEmail);
        $this->userRepository()->save($existing);
        $batch = $this->batchWithThirdEmail(mb_strtoupper($takenEmail, 'UTF-8'));

        try {
            $this->repository()->saveBatch($batch);
            self::fail('The duplicate email must fail the batch.');
        } catch (DuplicateEmailException) {
            $this->documentManager()->clear();
        }

        foreach ($batch->users as $user) {
            self::assertNull($this->userRepository()->findById($user->getId()));
        }
        self::assertNotNull($this->userRepository()->findById($existing->getId()));
    }

    public function testASuccessfulBatchIsKept(): void
    {
        $batch = $this->batchWithThirdEmail($this->faker->unique()->safeEmail());

        $this->repository()->saveBatch($batch);
        $this->documentManager()->clear();

        foreach ($batch->users as $user) {
            self::assertNotNull($this->userRepository()->findById($user->getId()));
        }
    }

    private function batchWithThirdEmail(string $thirdEmail): UserCollection
    {
        return new UserCollection([
            $this->user($this->faker->unique()->safeEmail()),
            $this->user($this->faker->unique()->safeEmail()),
            $this->user($thirdEmail),
            $this->user($this->faker->unique()->safeEmail()),
        ]);
    }

    private function user(string $email): User
    {
        $this->createdEmails[] = $email;
        $user = $this->container->get(UserFactoryInterface::class)->create(
            $email,
            $this->faker->name(),
            $this->faker->sha256(),
            $this->container->get(UuidTransformer::class)
                ->transformFromString($this->faker->uuid())
        );
        self::assertInstanceOf(User::class, $user);

        return $user;
    }

    private function repository(): MongoDBUserRepository
    {
        return new MongoDBUserRepository(
            $this->documentManager(),
            $this->container->get(ManagerRegistry::class),
            self::BATCH_SIZE
        );
    }

    private function userRepository(): UserRepositoryInterface
    {
        return $this->container->get(UserRepositoryInterface::class);
    }

    private function documentManager(): DocumentManager
    {
        return $this->container->get(DocumentManager::class);
    }
}
