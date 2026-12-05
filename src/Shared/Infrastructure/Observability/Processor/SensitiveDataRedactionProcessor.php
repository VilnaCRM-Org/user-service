<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Observability\Processor;

use Monolog\LogRecord;
use Monolog\Processor\ProcessorInterface;

/**
 * Defence in depth against PII and secrets reaching the logs.
 *
 * Log call sites must not pass sensitive values at all; this processor redacts
 * any such value that slips through, in both `context` and `extra`. Objects are
 * reduced because their properties cannot be inspected by key: a throwable keeps
 * only its class (its message may carry user input), a JsonSerializable object is
 * replaced by its redacted array form and any other object by its class name.
 * Stringable objects and date-times are kept.
 */
final class SensitiveDataRedactionProcessor implements ProcessorInterface
{
    public const REDACTED = '[REDACTED]';

    /**
     * Compared with the key lowercased and stripped of non-alphanumeric characters, so
     * `recovery_codes`, `recoveryCodes` and `Recovery-Codes` are the same key. Keys such as
     * `error_code` or `remainingCodes` are deliberately not matched.
     */
    private const SENSITIVE_KEYS = [
        'code',
        'codes',
        'recoverycode',
        'recoverycodes',
        'otp',
        'authorization',
        'cookie',
    ];

    /** Any key that ends with one of these, e.g. `attemptedEmail` or `refresh_token`. */
    private const SENSITIVE_SUFFIX_PATTERN =
        '/(email|password|passwd|token|secret|apikey)(address|value|hash)?$/';

    #[\Override]
    public function __invoke(LogRecord $record): LogRecord
    {
        return $record->with(
            context: $this->redact($record->context),
            extra: $this->redact($record->extra)
        );
    }

    /**
     * @param array<int|string, array|object|scalar|null> $data
     *
     * @return array<int|string, array|object|scalar|null>
     */
    private function redact(array $data): array
    {
        $redacted = [];
        foreach ($data as $key => $value) {
            $redacted[$key] = match (true) {
                $this->isSensitive((string) $key) => self::REDACTED,
                is_array($value) => $this->redact($value),
                $value instanceof \Throwable => ['class' => $value::class],
                $value instanceof \JsonSerializable => $this->redactSerializable($value),
                $this->isPlainObject($value) => $value::class,
                default => $value,
            };
        }

        return $redacted;
    }

    /**
     * @return array<int|string, array|object|scalar|null>
     */
    private function redactSerializable(\JsonSerializable $value): array
    {
        $serialized = $value->jsonSerialize();

        return $this->redact(is_array($serialized) ? $serialized : ['value' => $serialized]);
    }

    private function isPlainObject(object|string|int|float|bool|null $value): bool
    {
        return is_object($value)
            && !$value instanceof \Stringable
            && !$value instanceof \DateTimeInterface;
    }

    private function isSensitive(string $key): bool
    {
        $normalized = strtolower((string) preg_replace('/[^a-z0-9]/i', '', $key));

        return in_array($normalized, self::SENSITIVE_KEYS, true)
            || preg_match(self::SENSITIVE_SUFFIX_PATTERN, $normalized) === 1;
    }
}
