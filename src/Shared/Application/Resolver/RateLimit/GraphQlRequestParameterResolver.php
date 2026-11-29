<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

/**
 * Rebuilds the query, variables and operation name that API Platform executes for
 * a request, mirroring ApiPlatform\GraphQl\Action\EntrypointAction::parseRequest():
 * URL query parameters first, then the JSON body, the raw application/graphql body
 * or the multipart `operations` field override them (POST only).
 *
 * @psalm-type GraphQlParameters = array{
 *     query: array|bool|float|int|string|null,
 *     variables: array<array-key, array|bool|float|int|string|null>,
 *     operationName: array|bool|float|int|string|null
 * }
 */
final readonly class GraphQlRequestParameterResolver
{
    /**
     * @return GraphQlParameters|null null when the request body cannot be decoded
     *                                (API Platform rejects such requests with a 400)
     */
    public function resolve(Request $request): ?array
    {
        $queryParameters = $request->query->all();
        $parameters = [
            'query' => $queryParameters['query'] ?? null,
            'variables' => $this->decodeVariables($queryParameters['variables'] ?? null),
            'operationName' => $queryParameters['operationName'] ?? null,
        ];

        if (!$request->isMethod('POST')) {
            return $parameters;
        }

        return match ($request->getContentTypeFormat()) {
            'json' => $this->applyData($parameters, $request->getContent()),
            'graphql' => [...$parameters, 'query' => $request->getContent()],
            'form' => $this->applyData(
                $parameters,
                $request->request->all()['operations'] ?? null
            ),
            default => $parameters,
        };
    }

    /**
     * @param GraphQlParameters $parameters
     *
     * @return GraphQlParameters|null
     */
    private function applyData(array $parameters, array|bool|float|int|string|null $json): ?array
    {
        $data = is_string($json) ? json_decode($json, true) : null;
        if (!is_array($data)) {
            return null;
        }

        return [
            'query' => $data['query'] ?? $parameters['query'],
            'variables' => isset($data['variables'])
                ? $this->decodeVariables($data['variables'])
                : $parameters['variables'],
            'operationName' => $data['operationName'] ?? $parameters['operationName'],
        ];
    }

    /**
     * @return array<array-key, array|bool|float|int|string|null>
     */
    private function decodeVariables(array|bool|float|int|string|null $variables): array
    {
        if (is_string($variables)) {
            $variables = json_decode($variables, true);
        }

        return is_array($variables) ? $variables : [];
    }
}
