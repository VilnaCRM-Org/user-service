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
        $parameters = $this->fromUrlQuery($request);

        if (!$request->isMethod('POST')) {
            return $parameters;
        }

        if ($this->isGraphQlBody($request)) {
            return new GraphQlOperationParameters(
                $request->getContent(),
                $parameters->variables,
                $parameters->operationName
            );
        }

        return match ($request->getContentTypeFormat()) {
            'json' => $this->applyData($parameters, $request->getContent()),
            'form' => $this->applyData($parameters, $this->formOperations($request)),
            default => $parameters,
        };
    }

    private function fromUrlQuery(Request $request): GraphQlOperationParameters
    {
        $queryParameters = $request->query->all();

        return new GraphQlOperationParameters(
            $this->stringOrNull($queryParameters['query'] ?? null),
            $this->decodeVariables($queryParameters['variables'] ?? null),
            $this->stringOrNull($queryParameters['operationName'] ?? null),
        );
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
     * Same decision as `$request->getContentTypeFormat() === 'graphql'` in the API
     * Platform entrypoint: Symfony strips the parameters after `;` and then matches
     * the media type case-sensitively (`Application/GraphQL` is not GraphQL). The
     * `graphql` format is registered on the Request only later, by API Platform's
     * content negotiation, so the media type is compared directly.
     */
    private function isGraphQlBody(Request $request): bool
    {
        $contentType = (string) $request->headers->get('Content-Type');
        $separator = strpos($contentType, ';');
        $mediaType = $separator === false
            ? $contentType
            : trim(substr($contentType, 0, $separator));

        return $mediaType === 'application/graphql';
    }

    private function formOperations(Request $request): ?string
    {
        $operations = $request->request->all()['operations'] ?? null;

        return is_string($operations) ? $operations : null;
    }

    /**
     * @param array<array-key, array|scalar|null>|scalar|null $variables
     *
     * @return array<array-key, array|scalar|null>
     */
    private function decodeVariables(array|bool|float|int|string|null $variables): array
    {
        $decoded = is_string($variables) ? $this->decode($variables) : $variables;

        return is_array($decoded) ? $decoded : [];
    }

    /**
     * @return array<array-key, array|scalar|null>|scalar|null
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
     * @param array<array-key, array|scalar|null>|scalar|null $value
     */
    private function stringOrNull(array|bool|float|int|string|null $value): ?string
    {
        return is_string($value) ? $value : null;
    }
}
