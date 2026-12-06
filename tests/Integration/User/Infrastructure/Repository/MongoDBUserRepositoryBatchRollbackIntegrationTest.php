<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Infrastructure\Repository;

use App\Tests\Integration\IntegrationTestCase;
use App\Tests\Shared\User\Factory\TestUserFactory;
use App\User\Domain\Collection\UserCollection;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\DuplicateEmailException;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Repository\MongoDBUserBatchRollback;
use App\User\Infrastructure\Repository\MongoDBUserRepository;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\ODM\MongoDB\DocumentManager;
use Psr\Log\NullLogger;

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

    public function testAUserThatExistedBeforeTheBatchSurvivesTheRollback(): void
    {
        $takenEmail = $this->faker->unique()->safeEmail();
        $this->userRepository()->save($this->user($takenEmail));
        $existing = $this->user($this->faker->unique()->safeEmail());
        $this->userRepository()->save($existing);
        $this->documentManager()->clear();
        $batch = new UserCollection([
            $this->user($this->faker->unique()->safeEmail()),
            $existing,
            $this->user(mb_strtoupper($takenEmail, 'UTF-8')),
            $this->user($this->faker->unique()->safeEmail()),
        ]);

        try {
            $this->repository()->saveBatch($batch);
            self::fail('The duplicate email must fail the batch.');
        } catch (DuplicateEmailException) {
            $this->documentManager()->clear();
        }

        self::assertNotNull($this->userRepository()->findById($existing->getId()));
        self::assertNull($this->userRepository()->findById($batch->users[0]->getId()));
        self::assertNull($this->userRepository()->findById($batch->users[3]->getId()));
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

        return (new TestUserFactory($this->faker))->user($email);
    }

    private function repository(): MongoDBUserRepository
    {
        return new MongoDBUserRepository(
            $this->documentManager(),
            $this->container->get(ManagerRegistry::class),
            self::BATCH_SIZE,
            new MongoDBUserBatchRollback($this->documentManager(), new NullLogger())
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
