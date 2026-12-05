<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Observability\Processor;

use Monolog\LogRecord;
use Monolog\Processor\ProcessorInterface;

/**
 * Defence in depth against PII and secrets reaching the logs.
 *
 * Log call sites must not pass sensitive values at all; this processor redacts
 * any such value that slips through, in both `context` and `extra`.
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
        '/(email|password|passwd|token|secret|apikey)(address|value)?$/';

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
            $redacted[$key] = $this->redactEntry((string) $key, $value);
        }

        return $redacted;
    }

    private function redactEntry(
        string $key,
        object|array|string|int|float|bool|null $value
    ): object|array|string|int|float|bool|null {
        if ($this->isSensitive($key)) {
            return self::REDACTED;
        }

        return is_array($value) ? $this->redact($value) : $value;
    }

    private function isSensitive(string $key): bool
    {
        $normalized = strtolower((string) preg_replace('/[^a-z0-9]/i', '', $key));

        return in_array($normalized, self::SENSITIVE_KEYS, true)
            || preg_match(self::SENSITIVE_SUFFIX_PATTERN, $normalized) === 1;
    }
}
