<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Observability\Processor;

/**
 * Defence in depth against PII and secrets reaching the logs.
 *
 * Log call sites must not pass sensitive values at all; this class cleans
 * any that slip through, in the message and the context:
 * - the value of a sensitive key is replaced by `[REDACTED]`, at any depth;
 * - e-mail addresses are replaced by `[REDACTED_EMAIL]` in the message, in every
 *   string value and in every string key (keys that scrub to the same text get `#2`, `#3`, ...
 *   appended so no entry is lost), because exception messages from the infrastructure can carry them;
 *   internationalized domains and bracketed IP literals are matched byte-wise, so invalid
 *   UTF-8 never discards the message;
 * - a throwable is reduced to its class, file and line, and its message is dropped;
 * - a JsonSerializable object is replaced by its redacted array form, or by its class name
 *   when `jsonSerialize()` throws;
 * - a Stringable object is replaced by its scrubbed string form, or by its class name when
 *   `__toString()` throws;
 * - any other object is replaced by its class name, except date-times, which are kept;
 * - arrays and objects nested deeper than `MAX_DEPTH` are replaced by `[TRUNCATED]`, which
 *   also stops self-referencing JsonSerializable objects;
 * - a string that the matcher cannot process (for example when the PCRE backtrack limit is
 *   exhausted) is replaced by `[REDACTED_UNSCRUBBABLE]`, never returned raw and never emptied;
 * - all other values are kept.
 */
final class SensitiveDataRedactionProcessor
{
    public const REDACTED = '[REDACTED]';
    public const REDACTED_EMAIL = '[REDACTED_EMAIL]';
    public const UNSCRUBBABLE = '[REDACTED_UNSCRUBBABLE]';
    public const TRUNCATED = '[TRUNCATED]';
    public const MAX_DEPTH = 9;

    private const LOCAL_PART_PATTERN =
        '(?:"[^"\r\n]*"|[A-Za-z0-9!#$%&\'*+\/=?^_`{|}~.\-\x80-\xFF]+)';

    private const DOMAIN_NAME_PATTERN =
        '[A-Za-z0-9.\-\x80-\xFF]+\.[A-Za-z\x80-\xFF][A-Za-z0-9\-\x80-\xFF]+';

    private const IP_LITERAL_PATTERN = '\[[^\]\r\n\s]+\]';

    private const EMAIL_PATTERN = '/' . self::LOCAL_PART_PATTERN
        . '@(?:' . self::DOMAIN_NAME_PATTERN . '|' . self::IP_LITERAL_PATTERN . ')/';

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

    public function __construct(
        private readonly ObjectReducer $reducer,
        private readonly KeyDeduplicator $keys,
    ) {
    }

    public function scrub(string $value): string
    {
        return preg_replace(self::EMAIL_PATTERN, self::REDACTED_EMAIL, $value)
            ?? self::UNSCRUBBABLE;
    }

    /**
     * @param array<int|string, array|object|scalar|null> $data
     *
     * @return array<int|string, array|object|scalar|null>
     */
    public function redact(array $data): array
    {
        return $this->redactAt($data, 0);
    }

    /**
     * @param array<int|string, array|object|scalar|null> $data
     *
     * @return array<int|string, array|object|scalar|null>
     */
    private function redactAt(array $data, int $depth): array
    {
        $redacted = [];
        foreach ($data as $key => $value) {
            $redacted[$this->keys->unique($this->scrub((string) $key), $redacted)] =
                $this->isSensitive((string) $key)
                    ? self::REDACTED
                    : $this->redactValue($value, $depth);
        }

        return $redacted;
    }

    /**
     * @param array<int|string, array|object|scalar|null>|object|scalar|null $value
     *
     * @return array<int|string, array|object|scalar|null>|object|scalar|null
     */
    private function redactValue(mixed $value, int $depth): mixed
    {
        return match (true) {
            is_array($value), is_object($value) => $this->redactContainer($value, $depth),
            is_string($value) => $this->scrub($value),
            default => $value,
        };
    }

    /**
     * @param array<int|string, array|object|scalar|null>|object $value
     *
     * @return array<int|string, array|object|scalar|null>|object|string
     */
    private function redactContainer(array|object $value, int $depth): array|object|string
    {
        if ($depth >= self::MAX_DEPTH) {
            return self::TRUNCATED;
        }
        $reduced = $this->reducer->reduce($value);

        return match (true) {
            is_array($reduced) => $this->redactAt($reduced, $depth + 1),
            is_string($reduced) => $this->scrub($reduced),
            default => $reduced,
        };
    }

    private function isSensitive(string $key): bool
    {
        $normalized = strtolower((string) preg_replace('/[^a-z0-9]/i', '', $key));

        return in_array($normalized, self::SENSITIVE_KEYS, true)
            || preg_match(self::SENSITIVE_SUFFIX_PATTERN, $normalized) === 1;
    }
}
