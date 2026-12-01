<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\GraphQlFieldInputResolver;
use App\Shared\Application\Resolver\RateLimit\GraphQlMutationInvocationExtractor;
use App\Shared\Application\Resolver\RateLimit\GraphQlRequestParameterResolver;
use App\Shared\Application\Resolver\RateLimit\GraphQlRootFieldCollector;
use App\Tests\Unit\UnitTestCase;
use GraphQL\Language\Parser;
use Symfony\Component\HttpFoundation\Request;

final class GraphQlMutationInvocationExtractorOperationsTest extends UnitTestCase
{
    private const ENDPOINT = '/api/graphql';

    private GraphQlMutationInvocationExtractor $extractor;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->extractor = new GraphQlMutationInvocationExtractor(
            new GraphQlRequestParameterResolver($this->createJsonSerializer()),
            new GraphQlRootFieldCollector(),
            new GraphQlFieldInputResolver(),
            Parser::parse(...),
        );
    }

    public function testEveryVariableIsKeptWhenSeveralAreDeclared(): void
    {
        $request = $this->jsonRequest([
            'query' => 'mutation($a: X, $b: X, $c: X) { signInUser(input: $c) { id } }',
            'variables' => [
                'a' => ['email' => 'a@b.c'],
                'b' => ['email' => 'b@b.c'],
                'c' => ['email' => 'c@b.c'],
            ],
        ]);

        self::assertSame(['email' => 'c@b.c'], $this->extractor->extract($request)[0]->input);
    }

    public function testDefaultsAreAppliedNextToProvidedVariables(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation($a: X, $b: X = {email: "d@b.c"}, $c: X = {email: "e@b.c"})',
                '{ signInUser(input: $b) { id } refreshTokenUser(input: $c) { id } }',
            ]),
            'variables' => ['a' => ['email' => 'a@b.c']],
        ]);

        self::assertSame(
            [['email' => 'd@b.c'], ['email' => 'e@b.c']],
            array_column($this->extractor->extract($request), 'input')
        );
    }

    public function testAnonymousOperationIsSkippedWhenOperationNameIsGiven(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation { signOutUser(input: {}) { id } } ',
                'mutation B { refreshTokenUser(input: {}) { id } }',
            ]),
            'operationName' => 'B',
        ]);

        $invocations = $this->withoutPhpWarnings(
            fn (): array => $this->extractor->extract($request)
        );

        self::assertSame(['refreshTokenUser'], array_column($invocations, 'field'));
    }

    public function testQueryBesideMutationYieldsNothingWithoutOperationName(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'query Q { me { id } } ',
                'mutation M { signOutUser(input: {}) { id } }',
            ]),
        ]);

        self::assertSame([], $this->extractor->extract($request));
    }

    public function testMutationBesideQueryRunsWhenOperationNameSelectsIt(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'query Q { me { id } } ',
                'mutation M { signOutUser(input: {}) { id } }',
            ]),
            'operationName' => 'M',
        ]);

        self::assertSame(
            ['signOutUser'],
            array_column($this->extractor->extract($request), 'field')
        );
    }

    public function testFieldsSharingAResponseNameAreReportedOnceWithTheFirstInput(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation { signInUser(input: {email: "1@b.c"}) { id } ',
                '... on Mutation { signInUser(input: {email: "2@b.c"}) { id } } ',
                '...F } fragment F on Mutation { signInUser(input: {email: "3@b.c"}) { id } }',
            ]),
        ]);

        self::assertSame(
            [['email' => '1@b.c']],
            array_column($this->extractor->extract($request), 'input')
        );
    }

    public function testSameFieldUnderDifferentAliasesIsReportedPerAlias(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation { signInUser(input: {}) { id } ',
                'a: signInUser(input: {}) { id } b: refreshTokenUser(input: {}) { id } ',
                'refreshTokenUser(input: {}) { id } }',
            ]),
        ]);

        self::assertSame(
            ['signInUser', 'signInUser', 'refreshTokenUser', 'refreshTokenUser'],
            array_column($this->extractor->extract($request), 'field')
        );
    }

    public function testOperationNameMatchingNoOperationYieldsNothing(): void
    {
        $request = $this->jsonRequest([
            'query' => 'mutation A { signOutUser(input: {}) { id } }',
            'operationName' => 'Missing',
        ]);

        self::assertSame([], $this->extractor->extract($request));
    }

    public function testDocumentWithoutOperationYieldsNothing(): void
    {
        $request = $this->jsonRequest([
            'query' => 'fragment F on Mutation { signOutUser(input: {}) { id } }',
        ]);

        self::assertSame([], $this->extractor->extract($request));
    }

    public function testMutuallyRecursiveFragmentsAreExpandedOnce(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation { ...A } ',
                'fragment A on Mutation { signOutUser(input: {}) { id } ...B } ',
                'fragment B on Mutation { refreshTokenUser(input: {}) { id } ...A }',
            ]),
        ]);

        self::assertSame(
            ['signOutUser', 'refreshTokenUser'],
            array_column($this->extractor->extract($request), 'field')
        );
    }

    /**
     * @param array<string, array|bool|float|int|string|null> $body
     */
    private function jsonRequest(array $body): Request
    {
        return Request::create(
            self::ENDPOINT,
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/json'],
            json_encode($body, JSON_THROW_ON_ERROR)
        );
    }
}
