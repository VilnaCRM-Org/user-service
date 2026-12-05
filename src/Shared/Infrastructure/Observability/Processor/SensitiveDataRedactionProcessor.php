<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Observability\Processor;

use Monolog\LogRecord;
use Monolog\Processor\ProcessorInterface;

/**
 * Defence in depth against PII and secrets reaching the logs.
 *
 * Log call sites must not pass sensitive values at all; this processor cleans
 * any that slip through, in `message`, `context` and `extra`:
 * - the value of a sensitive key is replaced by `[REDACTED]`, at any depth;
 * - e-mail addresses are replaced by `[REDACTED_EMAIL]` in the message and in every
 *   string value, because exception messages from the infrastructure can carry them;
 * - a throwable is reduced to its class, file and line, and its message is dropped;
 * - a JsonSerializable object is replaced by its redacted array form;
 * - any other object that is not Stringable is replaced by its class name;
 * - Stringable objects, date-times and all other values are kept.
 */
final class SensitiveDataRedactionProcessor implements ProcessorInterface
{
    public const REDACTED = '[REDACTED]';
    public const REDACTED_EMAIL = '[REDACTED_EMAIL]';

    private const EMAIL_PATTERN = '/[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}/';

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
            message: $this->scrub($record->message),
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
                is_object($value) => $this->reduceObject($value),
                is_string($value) => $this->scrub($value),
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

    /**
     * @return array{class: class-string<\Throwable>, file: string, line: int}
     */
    private function describeThrowable(\Throwable $value): array
    {
        return ['class' => $value::class, 'file' => $value->getFile(), 'line' => $value->getLine()];
    }

    private function scrub(string $value): string
    {
        return (string) preg_replace(self::EMAIL_PATTERN, self::REDACTED_EMAIL, $value);
    }

    /**
     * @return array<int|string, array|object|scalar|null>|object|string
     */
    private function reduceObject(object $value): array|object|string
    {
        return match (true) {
            $value instanceof \Throwable => $this->describeThrowable($value),
            $value instanceof \JsonSerializable => $this->redactSerializable($value),
            $value instanceof \Stringable, $value instanceof \DateTimeInterface => $value,
            default => $value::class,
        };
    }

    private function isSensitive(string $key): bool
    {
        $normalized = strtolower((string) preg_replace('/[^a-z0-9]/i', '', $key));

        return in_array($normalized, self::SENSITIVE_KEYS, true)
            || preg_match(self::SENSITIVE_SUFFIX_PATTERN, $normalized) === 1;
    }
}
