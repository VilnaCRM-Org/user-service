<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\DTO\GraphQlMutationInvocation;
use App\Shared\Application\DTO\GraphQlMutationInvocations;
use Closure;
use GraphQL\Error\SyntaxError;
use GraphQL\Language\AST\DocumentNode;
use GraphQL\Language\AST\OperationDefinitionNode;
use Symfony\Component\HttpFoundation\Request;

/**
 * Rebuilds the GraphQL operation API Platform would execute for a request and
 * lists every root mutation field invocation together with its `input` argument.
 *
 * The request is decoded like the executor entrypoint does and the query is parsed
 * with the executor's own parser, so aliases, fragments, comments, commas and
 * inline or variable arguments cannot hide a mutation from the rate limiters.
 *
 * Security: CWE-799 - GraphQL endpoint bypasses per-endpoint rate limiters (#550).
 */
final readonly class GraphQlMutationInvocationExtractor
{
    private const INVOCATIONS_ATTRIBUTE = '_graphql_rate_limit_invocations';

    /**
     * @param Closure(string, array<string, bool>): DocumentNode $documentParser the executor's
     *        parser (webonyx offers it only as a static entry point, so the container
     *        injects it as a closure, see the `app.graphql.document_parser` service)
     */
    public function __construct(
        private GraphQlRequestParameterResolver $parameterResolver,
        private GraphQlRootFieldCollector $fieldCollector,
        private GraphQlFieldInputResolver $inputResolver,
        private Closure $documentParser,
    ) {
    }

    /**
     * The request body is parsed once: the result is kept on the request so every
     * rate-limit phase of the same request reuses it. Any other value under that
     * attribute was not stored here, so the body is parsed again.
     *
     * @return list<GraphQlMutationInvocation>
     */
    public function extract(Request $request): array
    {
        $cached = $request->attributes->get(self::INVOCATIONS_ATTRIBUTE);
        if ($cached instanceof GraphQlMutationInvocations) {
            return $cached->invocations;
        }

        $invocations = $this->buildInvocations($request);
        $request->attributes->set(
            self::INVOCATIONS_ATTRIBUTE,
            new GraphQlMutationInvocations($invocations)
        );

        return $invocations;
    }

    /**
     * @return list<GraphQlMutationInvocation>
     */
    private function buildInvocations(Request $request): array
    {
        $parameters = $this->parameterResolver->resolve($request);
        if ($parameters === null) {
            return [];
        }

        $document = $this->parseDocument($parameters->query);
        if ($document === null) {
            return [];
        }

        $operation = $this->selectOperation($document, $parameters->operationName);
        if ($operation === null) {
            return [];
        }

        return $this->invocationsOf(
            $document,
            $operation,
            $this->inputResolver->applyDefaults($operation, $parameters->variables)
        );
    }

    /**
     * @param array<array-key, array|bool|float|int|string|null> $variables
     *
     * @return list<GraphQlMutationInvocation>
     */
    private function invocationsOf(
        DocumentNode $document,
        OperationDefinitionNode $operation,
        array $variables
    ): array {
        $invocations = [];
        foreach ($this->fieldCollector->collect($document, $operation) as $field) {
            $invocations[] = new GraphQlMutationInvocation(
                $field->name->value,
                $this->inputResolver->resolveInput($field, $variables)
            );
        }

        return $invocations;
    }

    private function parseDocument(?string $query): ?DocumentNode
    {
        if ($query === null) {
            return null;
        }

        try {
            return ($this->documentParser)($query, ['noLocation' => true]);
        } catch (SyntaxError) {
            return null;
        }
    }

    /**
     * Mirrors the executor: without an operation name only a document holding exactly
     * one operation (of any kind) runs; otherwise the request is rejected unexecuted.
     * Only a mutation is rate limited.
     */
    private function selectOperation(
        DocumentNode $document,
        ?string $operationName
    ): ?OperationDefinitionNode {
        $operations = $this->operationsOf($document);
        $selected = $operationName === null
            ? $this->soleOperation($operations)
            : $this->namedOperation($operations, $operationName);

        return $selected?->operation === 'mutation' ? $selected : null;
    }

    /**
     * @return list<OperationDefinitionNode>
     */
    private function operationsOf(DocumentNode $document): array
    {
        $operations = [];
        foreach ($document->definitions as $definition) {
            if ($definition instanceof OperationDefinitionNode) {
                $operations[] = $definition;
            }
        }

        return $operations;
    }

    /**
     * @param list<OperationDefinitionNode> $operations
     */
    private function soleOperation(array $operations): ?OperationDefinitionNode
    {
        return count($operations) === 1 ? $operations[0] : null;
    }

    /**
     * @param list<OperationDefinitionNode> $operations
     */
    private function namedOperation(
        array $operations,
        string $operationName
    ): ?OperationDefinitionNode {
        foreach ($operations as $operation) {
            if ($operation->name?->value === $operationName) {
                return $operation;
            }
        }

        return null;
    }
}
