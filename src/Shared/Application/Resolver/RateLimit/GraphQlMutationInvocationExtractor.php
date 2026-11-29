<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\DTO\GraphQlMutationInvocation;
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
     * @return list<GraphQlMutationInvocation>
     */
    public function extract(Request $request): array
    {
        $parameters = $this->parameterResolver->resolve($request);
        if ($parameters === null) {
            return [];
        }

        $document = $this->parseDocument($parameters->query);
        if ($document === null) {
            return [];
        }

        $invocations = [];
        foreach ($this->selectOperations($document, $parameters->operationName) as $operation) {
            $variables = $this->inputResolver->applyDefaults($operation, $parameters->variables);
            foreach ($this->fieldCollector->collect($document, $operation) as $field) {
                $invocations[] = new GraphQlMutationInvocation(
                    $field->name->value,
                    $this->inputResolver->resolveInput($field, $variables)
                );
            }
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
     * @return list<OperationDefinitionNode>
     */
    private function selectOperations(
        DocumentNode $document,
        ?string $operationName
    ): array {
        $operations = [];
        foreach ($document->definitions as $definition) {
            if (
                $definition instanceof OperationDefinitionNode
                && $definition->operation === 'mutation'
                && ($operationName === null || $definition->name?->value === $operationName)
            ) {
                $operations[] = $definition;
            }
        }

        return $operations;
    }
}
