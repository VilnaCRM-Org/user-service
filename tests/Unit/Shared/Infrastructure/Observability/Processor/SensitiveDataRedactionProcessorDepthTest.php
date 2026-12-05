<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Observability\Processor;

use App\Shared\Infrastructure\Observability\Processor\KeyDeduplicator;
use App\Shared\Infrastructure\Observability\Processor\ObjectReducer;
use App\Shared\Infrastructure\Observability\Processor\SensitiveDataRedactionProcessor;
use App\Tests\Unit\UnitTestCase;

final class SensitiveDataRedactionProcessorDepthTest extends UnitTestCase
{
    private const MAX = SensitiveDataRedactionProcessor::MAX_DEPTH;
    private const TRUNCATED = SensitiveDataRedactionProcessor::TRUNCATED;

    private SensitiveDataRedactionProcessor $processor;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->processor = new SensitiveDataRedactionProcessor(
            new ObjectReducer(),
            new KeyDeduplicator()
        );
    }

    public function testRedactsNestingAtExactlyTheDepthBound(): void
    {
        $result = $this->processor->redact(
            $this->nest(['email' => $this->faker->email()], self::MAX)
        );

        self::assertSame(
            SensitiveDataRedactionProcessor::REDACTED,
            $this->descend($result, self::MAX, 'n')['email']
        );
    }

    public function testTruncatesNestingBeyondTheDepthBound(): void
    {
        $result = $this->processor->redact(
            $this->nest(['email' => $this->faker->email()], self::MAX + 1)
        );

        self::assertSame(self::TRUNCATED, $this->descend($result, self::MAX, 'n')['n']);
    }

    public function testTruncatesObjectsBeyondTheDepthBound(): void
    {
        $result = $this->processor->redact($this->nest(['n' => new \stdClass()], self::MAX));

        self::assertSame(self::TRUNCATED, $this->descend($result, self::MAX, 'n')['n']);
    }

    public function testKeepsObjectsAtExactlyTheDepthBound(): void
    {
        $result = $this->processor->redact($this->nest(['n' => new \stdClass()], self::MAX - 1));

        self::assertSame(\stdClass::class, $this->descend($result, self::MAX - 1, 'n')['n']);
    }

    public function testTerminatesOnASelfReferencingJsonSerializable(): void
    {
        $object = new class() implements \JsonSerializable {
            /**
             * @return array<string, array|object|string>
             */
            #[\Override]
            public function jsonSerialize(): array
            {
                return ['self' => $this, 'email' => 'a@example.com'];
            }
        };

        $result = $this->processor->redact(['o' => $object]);
        $deepest = $this->descend($result['o'], self::MAX - 1, 'self');

        self::assertSame(self::TRUNCATED, $deepest['self']);
        self::assertSame(SensitiveDataRedactionProcessor::REDACTED, $deepest['email']);
    }

    /**
     * @param array<string, array|object|string> $leaf
     *
     * @return array<string, array|object|string>
     */
    private function nest(array $leaf, int $levels): array
    {
        return $levels === 0 ? $leaf : $this->nest(['n' => $leaf], $levels - 1);
    }

    /**
     * @param array<string, array|object|string> $node
     *
     * @return array<string, array|object|string>
     */
    private function descend(array $node, int $steps, string $key): array
    {
        return $steps === 0 ? $node : $this->descend($node[$key], $steps - 1, $key);
    }
}
