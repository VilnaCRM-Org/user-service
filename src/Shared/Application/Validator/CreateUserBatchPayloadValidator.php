<?php

declare(strict_types=1);

namespace App\Shared\Application\Validator;

use App\Shared\Application\DTO\BatchEntriesResult;
use App\Shared\Application\Normalizer\BatchEntriesNormalizer;
use App\Shared\Application\Provider\BatchEmailProvider;
use InvalidArgumentException;

final class CreateUserBatchPayloadValidator
{
    private const MESSAGE_EMPTY = 'batch.empty';
    private const MESSAGE_TOO_LARGE = 'batch.too_large';
    private const MESSAGE_EMAIL_MISSING = 'batch.email.missing';
    private const MESSAGE_EMAIL_DUPLICATE = 'batch.email.duplicate';

    public function __construct(
        private readonly BatchEntriesNormalizer $normalizer,
        private readonly BatchEmailProvider $batchEmailProvider,
        private readonly int $maxSize
    ) {
        if ($maxSize < 1) {
            throw new InvalidArgumentException(
                sprintf('Batch max size must be at least 1, %d given.', $maxSize)
            );
        }
    }

    public function maxSize(): int
    {
        return $this->maxSize;
    }

    /**
     * @return array<string>
     *
     * @param string|array<array<string>> $value
     *
     * @psalm-param 'invalid'|list{0?: array{email?: 'user1@example.com'|'user@example.com', name?: 'Missing email'}, 1?: array{email: 'USER@example.com'|'user2@example.com'|'user@example.com'}, 2?: array{name: 'Missing'}} $value
     *
     * @psalm-return list<string>
     */
    public function validate(array|string $value): array
    {
        $result = $this->normalizer->normalize($value);
        $state = $result->state();

        return match ($state) {
            BatchEntriesResult::STATE_NOT_ITERABLE => [
                self::MESSAGE_EMAIL_MISSING,
            ],
            BatchEntriesResult::STATE_EMPTY => [
                self::MESSAGE_EMPTY,
            ],
            default => $this->validateEntries($result->entries()),
        };
    }

    /**
     * @param array<int, array|object|string|int|float|bool|null> $entries
     *
     * @return array<string>
     */
    private function validateEntries(array $entries): array
    {
        if (count($entries) > $this->maxSize) {
            return [self::MESSAGE_TOO_LARGE];
        }

        return $this->batchEmailProvider
            ->collect($entries)
            ->messages(
                self::MESSAGE_EMAIL_MISSING,
                self::MESSAGE_EMAIL_DUPLICATE
            );
    }
}
