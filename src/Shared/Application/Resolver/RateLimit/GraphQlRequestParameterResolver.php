<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\DTO\GraphQlOperationParameters;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\Serializer\Encoder\JsonDecode;
use Symfony\Component\Serializer\Encoder\JsonEncoder;
use Symfony\Component\Serializer\Exception\NotEncodableValueException;
use Symfony\Component\Serializer\SerializerInterface;

/**
 * Rebuilds the query, variables and operation name that API Platform executes for
 * a request, mirroring ApiPlatform\GraphQl\Action\EntrypointAction::parseRequest():
 * URL query parameters first, then the JSON body, the raw application/graphql body
 * (which replaces the query) or the multipart `operations` field override them
 * (POST only).
 *
 * @psalm-type JsonValue = array<array-key, array|bool|float|int|string|null>
 *     |bool|float|int|string|null
 */
final readonly class GraphQlRequestParameterResolver
{
    public function __construct(private SerializerInterface $serializer)
    {
    }

    /**
     * @return GraphQlOperationParameters|null null when the request body cannot be
     *                                         decoded (API Platform rejects it with a 400)
     */
    public function resolve(Request $request): ?GraphQlOperationParameters
    {
        $queryParameters = $request->query->all();
        $parameters = new GraphQlOperationParameters(
            $this->stringOrNull($queryParameters['query'] ?? null),
            $this->decodeVariables($queryParameters['variables'] ?? null),
            $this->stringOrNull($queryParameters['operationName'] ?? null),
        );

        if (!$request->isMethod('POST')) {
            return $parameters;
        }

        return match ($request->getContentTypeFormat()) {
            'json' => $this->applyData($parameters, $request->getContent()),
            'graphql' => new GraphQlOperationParameters(
                $request->getContent(),
                $parameters->variables,
                $parameters->operationName
            ),
            'form' => $this->applyData($parameters, $this->formOperations($request)),
            default => $parameters,
        };
    }

    private function applyData(
        GraphQlOperationParameters $parameters,
        ?string $json
    ): ?GraphQlOperationParameters {
        $data = $json === null ? null : $this->decode($json);
        if (!is_array($data)) {
            return null;
        }

        return new GraphQlOperationParameters(
            isset($data['query']) ? $this->stringOrNull($data['query']) : $parameters->query,
            isset($data['variables'])
                ? $this->decodeVariables($data['variables'])
                : $parameters->variables,
            isset($data['operationName'])
                ? $this->stringOrNull($data['operationName'])
                : $parameters->operationName,
        );
    }

    /**
     * @param JsonValue $variables
     *
     * @return array<array-key, array|bool|float|int|string|null>
     */
    private function decodeVariables(array|bool|float|int|string|null $variables): array
    {
        $decoded = is_string($variables) ? $this->decode($variables) : $variables;

        return is_array($decoded) ? $decoded : [];
    }

    /**
     * @return JsonValue
     */
    private function decode(string $json): array|bool|float|int|string|null
    {
        try {
            return $this->serializer->decode($json, JsonEncoder::FORMAT, [
                JsonDecode::ASSOCIATIVE => true,
            ]);
        } catch (NotEncodableValueException) {
            return null;
        }
    }

    /**
     * @param JsonValue $value
     */
    private function stringOrNull(array|bool|float|int|string|null $value): ?string
    {
        return is_string($value) ? $value : null;
    }
}
