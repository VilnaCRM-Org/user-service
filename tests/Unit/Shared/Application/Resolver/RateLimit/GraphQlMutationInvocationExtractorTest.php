<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\DTO\GraphQlMutationInvocation;
use App\Shared\Application\Resolver\RateLimit\GraphQlFieldInputResolver;
use App\Shared\Application\Resolver\RateLimit\GraphQlMutationInvocationExtractor;
use App\Shared\Application\Resolver\RateLimit\GraphQlRequestParameterResolver;
use App\Shared\Application\Resolver\RateLimit\GraphQlRootFieldCollector;
use App\Tests\Unit\UnitTestCase;
use GraphQL\Language\Parser;
use Symfony\Component\HttpFoundation\Request;

final class GraphQlMutationInvocationExtractorTest extends UnitTestCase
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

    public function testInlineArgumentsAreExtracted(): void
    {
        $request = $this->jsonRequest([
            'query' => 'mutation { signInUser(input: {email: "a@b.c", password: "x"}) { id } }',
        ]);

        self::assertEquals(
            [new GraphQlMutationInvocation('signInUser', ['email' => 'a@b.c', 'password' => 'x'])],
            $this->extractor->extract($request)
        );
    }

    public function testVariablesAreResolved(): void
    {
        $request = $this->jsonRequest([
            'query' => 'mutation($i: X!) { signInUser(input: $i) { id } }',
            'variables' => ['i' => ['email' => 'v@b.c']],
        ]);

        self::assertEquals(
            [new GraphQlMutationInvocation('signInUser', ['email' => 'v@b.c'])],
            $this->extractor->extract($request)
        );
    }

    public function testVariablesGivenAsJsonStringAreDecoded(): void
    {
        $request = $this->jsonRequest([
            'query' => 'mutation($i: X!) { signInUser(input: $i) { id } }',
            'variables' => '{"i":{"email":"s@b.c"}}',
        ]);

        self::assertSame('s@b.c', $this->extractor->extract($request)[0]->input['email']);
    }

    public function testVariableDefaultValueIsUsedWhenVariableOmitted(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation($i: X = {email: "d@b.c"}) ',
                '{ signInUser(input: $i) { id } }',
            ]),
        ]);

        self::assertSame('d@b.c', $this->extractor->extract($request)[0]->input['email']);
    }

    public function testProvidedVariableWinsOverDefaultValue(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation($i: X = {email: "d@b.c"}) ',
                '{ signInUser(input: $i) { id } }',
            ]),
            'variables' => ['i' => ['email' => 'p@b.c']],
        ]);

        self::assertSame('p@b.c', $this->extractor->extract($request)[0]->input['email']);
    }

    public function testAliasDoesNotHideTheFieldName(): void
    {
        $request = $this->jsonRequest([
            'query' => 'mutation { harmless: signInUser(input: {email: "a@b.c"}) { id } }',
        ]);

        self::assertSame('signInUser', $this->extractor->extract($request)[0]->field);
    }

    public function testCommentsAndCommasBetweenNameAndArgumentsAreHandled(): void
    {
        $request = $this->jsonRequest([
            'query' => "mutation {\n signInUser #c\n,(input: {email: \"c@b.c\",, p: 1}) { id }\n}",
        ]);

        self::assertSame('c@b.c', $this->extractor->extract($request)[0]->input['email']);
    }

    public function testNamedFragmentSpreadIsFollowed(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation { ...F } ',
                'fragment F on Mutation { refreshTokenUser(input: {}) { id } }',
            ]),
        ]);

        self::assertEquals(
            [new GraphQlMutationInvocation('refreshTokenUser', [])],
            $this->extractor->extract($request)
        );
    }

    public function testFragmentIsExpandedOnlyOnceAndUnknownFragmentIsIgnored(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation { ...F ...F ...Missing } ',
                'fragment F on Mutation { refreshTokenUser(input: {}) { id } ...F }',
            ]),
        ]);

        self::assertCount(1, $this->extractor->extract($request));
    }

    public function testInlineFragmentIsFollowed(): void
    {
        $request = $this->jsonRequest([
            'query' => 'mutation { ... on Mutation { signOutUser(input: {}) { id } } }',
        ]);

        self::assertSame('signOutUser', $this->extractor->extract($request)[0]->field);
    }

    public function testNestedSelectionsAreNotTreatedAsRootMutations(): void
    {
        $request = $this->jsonRequest([
            'query' => 'mutation { createUser(input: {}) { signInUser(input: {}) { id } } }',
        ]);

        self::assertEquals(
            [new GraphQlMutationInvocation('createUser', [])],
            $this->extractor->extract($request)
        );
    }

    public function testQueryOperationsAreIgnored(): void
    {
        $request = $this->jsonRequest(['query' => '{ signInUser(input: {}) { id } }']);

        self::assertSame([], $this->extractor->extract($request));
    }

    public function testOperationNameSelectsOnlyThatOperation(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation A { signOutUser(input: {}) { id } } ',
                'mutation B { refreshTokenUser(input: {}) { id } }',
            ]),
            'operationName' => 'B',
        ]);

        self::assertEquals(
            [new GraphQlMutationInvocation('refreshTokenUser', [])],
            $this->extractor->extract($request)
        );
    }

    public function testEveryMutationOperationIsExtractedWithoutOperationName(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation A { signOutUser(input: {}) { id } } ',
                'mutation B { refreshTokenUser(input: {}) { id } }',
            ]),
        ]);

        self::assertCount(2, $this->extractor->extract($request));
    }

    public function testUnknownOperationNameYieldsNothing(): void
    {
        $request = $this->jsonRequest([
            'query' => 'mutation A { signOutUser(input: {}) { id } }',
            'operationName' => 'Z',
        ]);

        self::assertSame([], $this->extractor->extract($request));
    }

    public function testRepeatedFieldsAreEachReportedWithTheirOwnInput(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation { a: signInUser(input: {email: "1@b.c"}) { id }',
                'b: signInUser(input: {email: "2@b.c"}) { id } }',
            ]),
        ]);

        $emails = array_column(array_column($this->extractor->extract($request), 'input'), 'email');

        self::assertSame(['1@b.c', '2@b.c'], $emails);
    }

    public function testSyntaxErrorYieldsNothing(): void
    {
        $request = $this->jsonRequest(['query' => 'mutation { signInUser(input: ']);

        self::assertSame([], $this->extractor->extract($request));
    }

    public function testNonStringQueryYieldsNothing(): void
    {
        self::assertSame([], $this->extractor->extract($this->jsonRequest(['query' => 12])));
    }

    public function testMissingOrNonObjectInputArgumentYieldsEmptyInput(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation { signInUser(password: "x") { id }',
                'refreshTokenUser(input: "str") { id } }',
            ]),
        ]);

        self::assertEquals(
            [
                new GraphQlMutationInvocation('signInUser', []),
                new GraphQlMutationInvocation('refreshTokenUser', []),
            ],
            $this->extractor->extract($request)
        );
    }

    public function testListAndNestedValuesAreResolved(): void
    {
        $request = $this->jsonRequest([
            'query' => implode(' ', [
                'mutation($ids: [String]) { signInUser(input:',
                '{tags: ["a", $ids], nested: {email: "n@b.c"}, n: 1, e: ENUM}) { id } }',
            ]),
            'variables' => ['ids' => ['x']],
        ]);

        self::assertSame(
            [
                'tags' => ['a', ['x']],
                'nested' => ['email' => 'n@b.c'],
                'n' => null,
                'e' => null,
            ],
            $this->extractor->extract($request)[0]->input
        );
    }

    public function testUndefinedVariableResolvesToNull(): void
    {
        $request = $this->jsonRequest([
            'query' => 'mutation { signInUser(input: {email: $missing}) { id } }',
        ]);

        self::assertSame(['email' => null], $this->extractor->extract($request)[0]->input);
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
