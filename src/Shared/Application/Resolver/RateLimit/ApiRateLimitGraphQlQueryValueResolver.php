<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

final readonly class ApiRateLimitGraphQlQueryValueResolver
{
    public function __construct(
        private ApiRateLimitGraphQlQueryInspector $graphQlQueryInspector,
    ) {
    }

    /**
     * @param array<array-key, array|string|int|float|bool|null> $jsonPayload
     * @param list<string> $keys
     */
    public function resolve(array $jsonPayload, array $keys): ?string
    {
        $query = $jsonPayload['query'] ?? null;
        if (!is_string($query)) {
            return null;
        }
        $operationName = $jsonPayload['operationName'] ?? null;
        $inspection = $this->graphQlQueryInspector->inspect(
            $query,
            is_string($operationName) ? $operationName : null
        );

        $variables = $jsonPayload['variables'] ?? null;
        return $inspection !== null
            ? $this->resolveGraphQlInspectionValue($inspection, $variables, $keys)
            : $this->resolveLegacyGraphQlQueryValue($query, $variables, $keys);
    }

    /**
     * @param array<array-key, array|string|int|float|bool|null>|string|int|float|bool|null $variables
     * @param list<string> $keys
     */
    private function resolveGraphQlInspectionValue(
        ApiRateLimitGraphQlQueryInspection $inspection,
        array|string|int|float|bool|null $variables,
        array $keys
    ): ?string {
        $inlineValue = $inspection->findArgumentStringValue($keys);
        if ($inlineValue !== null) {
            return $inlineValue;
        }

        if (!is_array($variables)) {
            return null;
        }

        $argumentValue = $inspection->findArgumentVariableValue($variables, $keys);
        if ($argumentValue !== null) {
            return $argumentValue;
        }

        return $inspection->findInputObjectVariableValue($variables, $keys);
    }

    /**
     * @param array<array-key, array|string|int|float|bool|null>|string|int|float|bool|null $variables
     * @param list<string> $keys
     */
    private function resolveLegacyGraphQlQueryValue(
        string $query,
        array|string|int|float|bool|null $variables,
        array $keys
    ): ?string {
        $inlineValue = $this->findGraphQlArgumentStringValue($query, $keys);
        if ($inlineValue !== null) {
            return $inlineValue;
        }

        if (!is_array($variables)) {
            return null;
        }

        $argumentValue = $this->findGraphQlArgumentVariableValue($query, $variables, $keys);
        if ($argumentValue !== null) {
            return $argumentValue;
        }

        return null;
    }

    /**
     * @param list<string> $keys
     */
    private function findGraphQlArgumentStringValue(string $query, array $keys): ?string
    {
        foreach ($keys as $key) {
            $pattern = '/\b' . preg_quote($key, '/') . '\s*:\s*"([^"]+)"/';
            if (preg_match($pattern, $query, $matches) === 1) {
                return $matches[1];
            }
        }

        return null;
    }

    /**
     * @param array<array-key, array|string|int|float|bool|null> $variables
     * @param list<string> $keys
     */
    private function findGraphQlArgumentVariableValue(
        string $query,
        array $variables,
        array $keys
    ): ?string {
        foreach ($keys as $key) {
            $pattern = '/\b' . preg_quote($key, '/') . '\s*:\s*\$([A-Za-z_]\w*)\b/';
            if (preg_match($pattern, $query, $matches) !== 1) {
                continue;
            }

            $value = $variables[$matches[1]] ?? null;
            if (is_string($value) && $value !== '') {
                return $value;
            }
        }

        return null;
    }
}
