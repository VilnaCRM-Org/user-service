<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Application\Transformer\PasskeyAllowedOriginTransformer;
use App\User\Application\Validator\PasskeyRpIdValidator;

use function array_filter;
use function array_map;
use function array_values;
use function explode;
use function filter_var;

use InvalidArgumentException;

use function sprintf;
use function str_ends_with;
use function str_starts_with;
use function strtolower;
use function trim;

final readonly class PasskeyConfigurationFactory
{
    private const MAX_TIMEOUT_SECONDS = 600;
    private const MAX_CHALLENGE_TTL_SECONDS = 600;
    private const PUBLIC_SUFFIX_LIST_PATH =
        __DIR__ . '/../../../../config/passkey/public_suffix_list.dat';

    public function __construct(
        private PasskeyAllowedOriginTransformer $allowedOriginTransformer,
        private PasskeyRpIdValidator $rpIdValidator
    ) {
    }

    public function create(
        string $rpId,
        string $rpName,
        string $allowedOrigins,
        int $timeoutSeconds,
        int $challengeTtlSeconds,
        string $appEnv = 'dev',
        string $publicSuffixListPath = self::PUBLIC_SUFFIX_LIST_PATH
    ): PasskeyConfiguration {
        $this->assertRelyingParty(trim($rpId), $rpName, $appEnv, $publicSuffixListPath);
        $this->assertSecondsWithinLimit(
            $timeoutSeconds,
            self::MAX_TIMEOUT_SECONDS,
            'Passkey timeout'
        );
        $this->assertSecondsWithinLimit(
            $challengeTtlSeconds,
            self::MAX_CHALLENGE_TTL_SECONDS,
            'Passkey challenge TTL'
        );

        $normalizedRpId = strtolower(trim($rpId));

        return new PasskeyConfiguration(
            $normalizedRpId,
            trim($rpName),
            $this->normalizeAllowedOrigins($allowedOrigins, $appEnv, $normalizedRpId),
            $timeoutSeconds,
            $challengeTtlSeconds
        );
    }

    private function assertRelyingParty(
        string $rpId,
        string $rpName,
        string $appEnv,
        string $publicSuffixListPath
    ): void {
        if ($rpId === '') {
            throw new InvalidArgumentException('Passkey relying party ID must be configured.');
        }

        $this->assertRpId($rpId, $appEnv, $publicSuffixListPath);

        if (trim($rpName) === '') {
            throw new InvalidArgumentException('Passkey relying party name must be configured.');
        }
    }

    private function assertSecondsWithinLimit(
        int $seconds,
        int $maximumSeconds,
        string $name
    ): void {
        if ($seconds <= 0) {
            throw new InvalidArgumentException(sprintf('%s must be greater than zero.', $name));
        }

        if ($seconds > $maximumSeconds) {
            throw new InvalidArgumentException(sprintf(
                '%s must not exceed %d seconds.',
                $name,
                $maximumSeconds
            ));
        }
    }

    /**
     * @return list<string>
     */
    private function normalizeAllowedOrigins(
        string $allowedOrigins,
        string $appEnv,
        string $rpId
    ): array {
        $origins = array_values(array_filter(
            array_map(
                static fn (string $origin): string => trim($origin),
                explode(',', $allowedOrigins)
            ),
            static fn (string $origin): bool => $origin !== ''
        ));

        if ($origins === []) {
            throw new InvalidArgumentException(
                'At least one passkey allowed origin must be configured.'
            );
        }

        return array_map(
            fn (string $origin): string => $this->allowedOriginTransformer->normalize(
                $origin,
                $appEnv,
                $rpId
            ),
            $origins
        );
    }

    private function assertRpId(string $rpId, string $appEnv, string $publicSuffixListPath): void
    {
        if (str_starts_with($rpId, '.') || str_ends_with($rpId, '.')) {
            throw new InvalidArgumentException('Passkey relying party ID must be a host name.');
        }

        if (
            filter_var($rpId, FILTER_VALIDATE_IP) !== false
            || filter_var($rpId, FILTER_VALIDATE_DOMAIN, FILTER_FLAG_HOSTNAME) === false
        ) {
            throw new InvalidArgumentException('Passkey relying party ID must be a host name.');
        }

        $this->rpIdValidator->assertProductionHostName($rpId, $appEnv, $publicSuffixListPath);
    }
}
