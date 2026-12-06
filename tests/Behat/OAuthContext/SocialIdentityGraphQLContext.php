<?php

declare(strict_types=1);

namespace App\Tests\Behat\OAuthContext;

use App\Tests\Behat\UserContext\UserOperationsState;
use App\Tests\Behat\UserGraphQLContext\UserGraphQLRequestExecutor;
use App\Tests\Behat\UserGraphQLContext\UserGraphQLState;
use Behat\Behat\Context\Context;
use PHPUnit\Framework\Assert;
use Symfony\Component\DependencyInjection\Attribute\Autowire;
use Symfony\Component\HttpFoundation\Response;

/**
 * GraphQL steps for listing and unlinking social sign-in providers.
 */
final readonly class SocialIdentityGraphQLContext implements Context
{
    private const LIST_QUERY
        = '{ socialIdentities { edges { node { provider createdAt lastUsedAt } } } }';

    public function __construct(
        private UserOperationsState $state,
        private UserGraphQLState $graphQlState,
        private UserGraphQLRequestExecutor $graphQlExecutor,
        #[Autowire('%api_url_prefix%')]
        private string $apiPrefix,
    ) {
    }

    /**
     * @When I query my linked social identities through GraphQL
     */
    public function iQueryMyLinkedSocialIdentities(): void
    {
        $this->graphQlState->setQuery(self::LIST_QUERY);
        $this->graphQlExecutor->sendCurrentQuery();
    }

    /**
     * @When I query the social identity with id :id through GraphQL
     */
    public function iQueryTheSocialIdentityById(string $id): void
    {
        $this->graphQlState->setQuery(sprintf(
            '{ socialIdentity(id: "%s/social_identities/%s") { provider createdAt lastUsedAt } }',
            $this->apiPrefix,
            $id
        ));
        $this->graphQlExecutor->sendCurrentQuery();
    }

    /**
     * @When I unlink the :provider social identity through GraphQL
     */
    public function iUnlinkTheSocialIdentity(string $provider): void
    {
        $this->graphQlState->setQueryName('unlinkSocialIdentityUser');
        $this->graphQlState->setQuery(sprintf(
            'mutation { unlinkSocialIdentityUser(input: {provider: "%s"}) { user { success } } }',
            $provider
        ));
        $this->graphQlExecutor->sendCurrentQuery();
    }

    /**
     * @Then the GraphQL social identities should be exactly :providers
     */
    public function theGraphQlSocialIdentitiesShouldBeExactly(string $providers): void
    {
        $nodes = $this->extractNodes();
        $listed = array_map(static fn (array $node): string => (string) $node['provider'], $nodes);
        $expected = $providers === '' ? [] : explode(',', $providers);
        sort($listed);
        sort($expected);

        Assert::assertSame($expected, $listed);
    }

    /**
     * @Then every listed social identity should expose when it was linked and last used
     */
    public function everyListedSocialIdentityShouldExposeTimestamps(): void
    {
        foreach ($this->extractNodes() as $node) {
            Assert::assertSame(['provider', 'createdAt', 'lastUsedAt'], array_keys($node));
            Assert::assertNotFalse(date_create((string) $node['createdAt']));
            Assert::assertNotFalse(date_create((string) $node['lastUsedAt']));
        }
    }

    /**
     * @Then the GraphQL response body should not contain :text
     */
    public function theGraphQlResponseBodyShouldNotContain(string $text): void
    {
        $content = (string) $this->requireResponse()->getContent();
        Assert::assertStringNotContainsString($text, $content);
    }

    /**
     * @Then the GraphQL social identity provider should be :provider
     */
    public function theGraphQlSocialIdentityShouldBe(string $provider): void
    {
        $identity = $this->decodeItemResponse();

        Assert::assertIsArray($identity);
        Assert::assertSame($provider, $identity['provider'] ?? null);
    }

    /**
     * @Then the GraphQL social identity should be null
     */
    public function theGraphQlSocialIdentityShouldBeNull(): void
    {
        Assert::assertNull($this->decodeItemResponse());
    }

    /**
     * @return array<string, string>|null
     */
    private function decodeItemResponse(): ?array
    {
        $content = (string) $this->requireResponse()->getContent();
        /** @var array<string, array<string, array<string, string>|null>> $body */
        $body = json_decode($content, true);
        Assert::assertArrayNotHasKey('errors', $body, $content);
        Assert::assertArrayHasKey('socialIdentity', $body['data'], $content);

        return $body['data']['socialIdentity'];
    }

    /**
     * @return list<array<string, string>>
     */
    private function extractNodes(): array
    {
        $body = $this->decodeResponse();
        $content = (string) $this->requireResponse()->getContent();
        Assert::assertArrayNotHasKey('errors', $body, $content);
        $edges = $body['data']['socialIdentities']['edges'] ?? null;
        Assert::assertIsArray($edges);

        return array_map(static fn (array $edge): array => $edge['node'], $edges);
    }

    /**
     * @return array<string, array<string, array<string, array<int, array<string, array<string, string>>>>>>
     */
    private function decodeResponse(): array
    {
        $decoded = json_decode((string) $this->requireResponse()->getContent(), true);
        Assert::assertIsArray($decoded);

        return $decoded;
    }

    private function requireResponse(): Response
    {
        $response = $this->state->response;
        Assert::assertInstanceOf(Response::class, $response);

        return $response;
    }
}
