<?php

declare(strict_types=1);

namespace App\Tests\Integration\Shared\Application\Validator\Constraint;

use App\Tests\Integration\Shared\SharedIntegrationTestCase;
use App\User\Application\DTO\UserRegisterBatchDto;
use Symfony\Component\Validator\Validator\ValidatorInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

final class CreateUserBatchConstraintIntegrationTest extends SharedIntegrationTestCase
{
    private const MAX_SIZE = 100;

    private ValidatorInterface $validator;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->validator = $this->container->get(ValidatorInterface::class);
    }

    public function testRestPayloadAboveLimitIsRejectedBeforeEntryValidation(): void
    {
        $violations = $this->validator->validate(
            new UserRegisterBatchDto($this->createInvalidEntries(self::MAX_SIZE + 1))
        );

        $this->assertCount(1, $violations);
        $this->assertSame($this->expectedMessage(), $violations[0]->getMessage());
    }

    public function testPayloadAtLimitStillRunsEntryValidation(): void
    {
        $violations = $this->validator->validate(
            new UserRegisterBatchDto($this->createInvalidEntries(self::MAX_SIZE))
        );

        $this->assertGreaterThan(0, $violations->count());
        $this->assertNotSame($this->expectedMessage(), $violations[0]->getMessage());
    }

    public function testTooLargeMessageAgreesWithLimitInEnglish(): void
    {
        $translator = $this->container->get(TranslatorInterface::class);

        $this->assertSame(
            'Batch must not contain more than 1 user',
            $translator->trans('batch.too_large', ['max' => 1], 'validators', 'en')
        );
        $this->assertSame(
            'Batch must not contain more than 2 users',
            $translator->trans('batch.too_large', ['max' => 2], 'validators', 'en')
        );
    }

    public function testTooLargeMessageAgreesWithLimitInUkrainian(): void
    {
        $translator = $this->container->get(TranslatorInterface::class);
        $prefix = 'Група не повинна містити більше ніж ';
        $expected = [
            1 => 'користувача',
            3 => 'користувачів',
            5 => 'користувачів',
            21 => 'користувача',
            100 => 'користувачів',
        ];

        foreach ($expected as $max => $noun) {
            $this->assertSame(
                $prefix . $max . ' ' . $noun,
                $translator->trans('batch.too_large', ['max' => $max], 'validators', 'uk')
            );
        }
    }

    private function expectedMessage(): string
    {
        return 'Batch must not contain more than ' . self::MAX_SIZE . ' users';
    }

    /**
     * @return array<int, array{email: string, initials: string, password: string}>
     */
    private function createInvalidEntries(int $count): array
    {
        $entries = [];

        for ($index = 0; $index < $count; $index++) {
            $entries[] = [
                'email' => $index . $this->faker->unique()->safeEmail(),
                'initials' => $this->faker->name(),
                'password' => 'weak',
            ];
        }

        return $entries;
    }
}
