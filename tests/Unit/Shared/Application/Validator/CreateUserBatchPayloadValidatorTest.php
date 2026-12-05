<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Validator;

use App\Shared\Application\Normalizer\BatchEntriesNormalizer;
use App\Shared\Application\Provider\BatchEmailProvider;
use App\Shared\Application\Resolver\BatchEmailResolver;
use App\Shared\Application\Validator\CreateUserBatchPayloadValidator;
use App\Tests\Unit\UnitTestCase;

final class CreateUserBatchPayloadValidatorTest extends UnitTestCase
{
    private const MAX_SIZE = 3;

    private CreateUserBatchPayloadValidator $validator;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->validator = new CreateUserBatchPayloadValidator(
            new BatchEntriesNormalizer(),
            new BatchEmailProvider(new BatchEmailResolver()),
            self::MAX_SIZE
        );
    }

    public function testReturnsMissingEmailMessageWhenPayloadNotIterable(): void
    {
        $this->assertSame(['batch.email.missing'], $this->validator->validate('invalid'));
    }

    public function testReturnsEmptyMessageWhenPayloadEmpty(): void
    {
        $this->assertSame(['batch.empty'], $this->validator->validate([]));
    }

    public function testReturnsMissingAndDuplicateMessagesForInvalidBatchEntries(): void
    {
        $payload = [
            ['email' => 'USER@example.com'],
            ['email' => 'user@example.com'],
            ['name' => 'Missing'],
        ];

        $this->assertSame(
            ['batch.email.missing', 'batch.email.duplicate'],
            $this->validator->validate($payload)
        );
    }

    public function testExposesConfiguredMaxSize(): void
    {
        $this->assertSame(self::MAX_SIZE, $this->validator->maxSize());
    }

    public function testAcceptsBatchAtTheMaximumSize(): void
    {
        $this->assertSame([], $this->validator->validate($this->createEntries(self::MAX_SIZE)));
    }

    public function testRejectsBatchAboveTheMaximumSize(): void
    {
        $this->assertSame(
            ['batch.too_large'],
            $this->validator->validate($this->createEntries(self::MAX_SIZE + 1))
        );
    }

    public function testReportsOnlySizeViolationForOversizedBatchWithInvalidEntries(): void
    {
        $entries = array_fill(0, self::MAX_SIZE + 1, ['name' => $this->faker->name()]);

        $this->assertSame(['batch.too_large'], $this->validator->validate($entries));
    }

    /**
     * @return array<int, array<string, string>>
     */
    private function createEntries(int $count): array
    {
        $entries = [];

        for ($index = 0; $index < $count; $index++) {
            $entries[] = ['email' => $index . $this->faker->unique()->safeEmail()];
        }

        return $entries;
    }
}
