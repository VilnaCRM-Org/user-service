<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\Serializer\Encoder\JsonDecode;
use Symfony\Component\Serializer\Encoder\JsonEncoder;
use Symfony\Component\Serializer\Exception\NotEncodableValueException;
use Symfony\Component\Serializer\SerializerInterface;

final readonly class ApiRateLimitPayloadValueResolver
{
    public function __construct(
        private SerializerInterface $serializer,
        private ApiRateLimitGraphQlQueryValueResolver $graphQlQueryValueResolver,
    ) {
    }

    /**
     * @param list<string> $keys
     */
    public function resolve(Request $request, array $keys): ?string
    {
        $rawPayload = trim($request->getContent());
        $jsonValue = $this->resolveJsonPayloadValue($rawPayload, $keys);
        if ($jsonValue !== null) {
            return $jsonValue;
        }

        return $this->resolveFormPayloadValue($rawPayload, $keys);
    }

    /**
     * @param list<string> $keys
     */
    public function resolveTopLevel(Request $request, array $keys): ?string
    {
        $rawPayload = trim($request->getContent());
        $jsonPayload = $this->decodeJsonPayload($rawPayload);
        if ($jsonPayload !== null) {
            return $this->findTopLevelStringValue($jsonPayload, $keys);
        }

        return $this->resolveTopLevelFormPayloadValue($request, $rawPayload, $keys);
    }

    /**
     * Reads a string value from the top level of a nested JSON payload path (e.g.
     * GraphQL `variables.input.pendingSessionId`). Returns null when the path or
     * value is missing.
     *
     * @param list<string> $path
     * @param list<string> $keys
     */
    public function resolveNested(Request $request, array $path, array $keys): ?string
    {
        $payload = $this->decodeJsonPayload($request->getContent());

        foreach ($path as $segment) {
            $next = $payload[$segment] ?? null;
            if (!is_array($next)) {
                return null;
            }

            $payload = $next;
        }

        return is_array($payload) ? $this->findTopLevelStringValue($payload, $keys) : null;
    }

    /**
     * @param list<string> $keys
     */
    private function resolveJsonPayloadValue(string $rawPayload, array $keys): ?string
    {
        $jsonPayload = $this->decodeJsonPayload($rawPayload);
        if ($jsonPayload === null) {
            return null;
        }

        $graphQlValue = $this->graphQlQueryValueResolver->resolve($jsonPayload, $keys);
        if ($graphQlValue !== null) {
            return $graphQlValue;
        }

        return $this->findStringValue($jsonPayload, $keys);
    }

    /**
     * @return array<array-key, array|string|int|float|bool|null>|null
     */
    private function decodeJsonPayload(string $rawPayload): ?array
    {
        try {
            $jsonPayload = $this->serializer->decode(
                $rawPayload,
                JsonEncoder::FORMAT,
                [JsonDecode::ASSOCIATIVE => true],
            );
        } catch (NotEncodableValueException) {
            return null;
        }

        return is_array($jsonPayload) ? $jsonPayload : null;
    }

    /**
     * @param list<string> $keys
     */
    private function resolveFormPayloadValue(string $rawPayload, array $keys): ?string
    {
        parse_str($rawPayload, $formPayload);

        return $this->findStringValue($formPayload, $keys);
    }

    /**
     * @param list<string> $keys
     */
    private function resolveTopLevelFormPayloadValue(
        Request $request,
        string $rawPayload,
        array $keys
    ): ?string {
        $formPayload = $request->request->all();
        if ($formPayload === []) {
            parse_str($rawPayload, $formPayload);
        }

        return $this->findTopLevelStringValue($formPayload, $keys);
    }

    /**
     * @param array<array-key, array|string|int|float|bool|null> $payload
     * @param list<string> $keys
     */
    private function findTopLevelStringValue(array $payload, array $keys): ?string
    {
        foreach ($keys as $key) {
            $value = $payload[$key] ?? null;
            if (is_string($value) && $value !== '') {
                return $value;
            }
        }

        return null;
    }

    /**
     * @param array<array-key, array|string|int|float|bool|null> $payload
     * @param list<string> $keys
     */
    private function findStringValue(array $payload, array $keys): ?string
    {
        foreach ($payload as $key => $value) {
            $resolved = $this->resolvePayloadEntry($key, $value, $keys);
            if ($resolved !== null) {
                return $resolved;
            }
        }

        return null;
    }

    /**
     * @param array<array-key, array|string|int|float|bool|null>|string|int|float|bool|null $value
     * @param list<string> $keys
     */
    private function resolvePayloadEntry(
        int|string $key,
        array|string|int|float|bool|null $value,
        array $keys
    ): ?string {
        if (is_string($key) && $this->isMatchingStringValue($key, $value, $keys)) {
            return $value;
        }

        return is_array($value) ? $this->findStringValue($value, $keys) : null;
    }

    /**
     * @param array<array-key, array|string|int|float|bool|null>|string|int|float|bool|null $value
     * @param list<string> $keys
     */
    private function isMatchingStringValue(
        string $key,
        array|string|int|float|bool|null $value,
        array $keys
    ): bool {
        return in_array($key, $keys, true) && is_string($value) && $value !== '';
    }
}
