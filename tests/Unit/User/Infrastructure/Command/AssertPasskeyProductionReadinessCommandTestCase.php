<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Command;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Infrastructure\Command\AssertPasskeyProductionReadinessCommand;
use ArrayIterator;
use ArrayObject;
use Doctrine\ODM\MongoDB\DocumentManager;
use MongoDB\Collection;
use MongoDB\Model\IndexInfo;
use PHPUnit\Framework\MockObject\MockObject;

abstract class AssertPasskeyProductionReadinessCommandTestCase extends UnitTestCase
{
    /**
     * @param list<object> $credentialIndexes
     * @param list<object> $challengeIndexes
     */
    protected function createCommand(
        PasskeyConfiguration $configuration,
        array $credentialIndexes,
        array $challengeIndexes
    ): AssertPasskeyProductionReadinessCommand {
        return new AssertPasskeyProductionReadinessCommand(
            $this->createDocumentManager($credentialIndexes, $challengeIndexes),
            $configuration
        );
    }

    /**
     * @param list<object> $credentialIndexes
     * @param list<object> $challengeIndexes
     */
    protected function createDocumentManager(
        array $credentialIndexes,
        array $challengeIndexes
    ): DocumentManager&MockObject {
        $documentManager = $this->createMock(DocumentManager::class);
        $documentManager
            ->method('getDocumentCollection')
            ->willReturnMap([
                [
                    PasskeyCredential::class,
                    $this->createCollection($credentialIndexes),
                ],
                [
                    PasskeyChallenge::class,
                    $this->createCollection($challengeIndexes),
                ],
            ]);

        return $documentManager;
    }

    /**
     * @param list<object> $indexes
     */
    protected function createCollection(array $indexes): Collection&MockObject
    {
        $collection = $this->createMock(Collection::class);
        $collection
            ->method('listIndexes')
            ->willReturn(new ArrayIterator($indexes));

        return $collection;
    }

    protected function createValidConfiguration(): PasskeyConfiguration
    {
        $rpId = $this->faker->domainName();

        return new PasskeyConfiguration(
            $rpId,
            $this->faker->company(),
            [sprintf('https://app.%s', $rpId)],
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600)
        );
    }

    /**
     * @return list<IndexInfo>
     */
    protected function requiredCredentialIndexes(): array
    {
        return [
            $this->uniqueIndex(['credential_id' => 1]),
            $this->index(['user_id' => 1]),
        ];
    }

    /**
     * @return list<IndexInfo>
     */
    protected function requiredChallengeIndexes(): array
    {
        return [
            $this->index(['purpose' => 1, 'user_id' => 1]),
            $this->ttlIndex(['expires_at' => 1], 0),
        ];
    }

    /**
     * @param array<string, int> $key
     */
    protected function index(array $key): IndexInfo
    {
        return $this->indexWithOptions($key, []);
    }

    /**
     * @param array<string, int> $key
     * @param array<string, bool|int|array<string, bool|int|string|array<string, bool>>> $options
     */
    protected function uniqueIndex(array $key, array $options = []): IndexInfo
    {
        return $this->indexWithOptions($key, ['unique' => true, ...$options]);
    }

    /**
     * @param array<string, int> $key
     * @param array<string, bool|int|array<string, bool|int|string|array<string, bool>>> $options
     */
    protected function ttlIndex(
        array $key,
        int $expireAfterSeconds,
        array $options = []
    ): IndexInfo {
        return $this->indexWithOptions($key, [
            'expireAfterSeconds' => $expireAfterSeconds,
            ...$options,
        ]);
    }

    /**
     * @param array<string, int> $key
     * @param array<string, bool|int|array<string, bool|int|string|array<string, bool>>> $options
     */
    protected function indexWithOptions(array $key, array $options): IndexInfo
    {
        return new IndexInfo([
            'v' => 2,
            'name' => implode('_', array_keys($key)),
            'key' => $key,
            ...$options,
        ]);
    }
}
