<?php

declare(strict_types=1);

namespace App\Tests\Behat\OAuthContext;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Infrastructure\Provider\DeterministicOAuthProvider;
use App\Tests\Behat\UserContext\RateLimiterTestHelper;
use App\Tests\Behat\UserContext\UserOperationsState;
use App\Tests\Behat\UserGraphQLContext\UserGraphQLRequestExecutor;
use App\Tests\Behat\UserGraphQLContext\UserGraphQLState;
use App\Tests\Shared\OAuth\Support\RecordingOAuthPublisher;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\UserRepositoryInterface;
use Behat\Behat\Context\Context;
use DateTimeImmutable;
use PHPUnit\Framework\Assert;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\RateLimiter\RateLimiterFactory;

/**
 * Steps for linking, listing and unlinking social sign-in providers.
 */
final readonly class SocialIdentityContext implements Context
{
    private const LIST_QUERY
        = '{ socialIdentities { edges { node { provider createdAt lastUsedAt } } } }';

    public function __construct(
        private UserOperationsState $state,
        private UserGraphQLState $graphQlState,
        private UserGraphQLRequestExecutor $graphQlExecutor,
        private SocialIdentityRepositoryInterface $identities,
        private UserRepositoryInterface $users,
        private IdFactoryInterface $idFactory,
        private RecordingOAuthPublisher $publisher,
        private RateLimiterTestHelper $rateLimiterTestHelper,
        private RateLimiterFactory $socialLinkStartLimiter,
        private RateLimiterFactory $socialUnlinkLimiter,
    ) {
    }

    /**
     * @BeforeScenario
     */
    public function resetRecordedEvents(): void
    {
        $this->publisher->reset();
    }

    /**
     * @Given I store the literal :value as :key
     */
    public function iStoreValueAs(string $value, string $key): void
    {
        $this->state->{$key} = $value;
    }

    /**
     * @Given the :provider account :code is linked to user :email
     */
    public function theProviderAccountIsLinkedToUser(
        string $provider,
        string $code,
        string $email,
    ): void {
        $this->identities->save(new SocialIdentity(
            $this->idFactory->create(),
            OAuthProvider::fromString($provider),
            DeterministicOAuthProvider::providerIdFor($provider, $code),
            $this->requireUser($email)->getId(),
            new DateTimeImmutable('-2 days'),
        ));
    }

    /**
     * @Given user :email has no known password
     */
    public function userHasNoKnownPassword(string $email): void
    {
        $user = $this->requireUser($email);
        $user->setHasPassword(false);
        $this->users->save($user);
    }

    /**
     * @Given :count social link start requests have been sent within 1 minute
     */
    public function socialLinkStartRequestsHaveBeenSent(int $count): void
    {
        $this->rateLimiterTestHelper->consume(
            $this->socialLinkStartLimiter,
            $this->rateLimiterTestHelper->buildUserKey($this->currentUserId()),
            $count
        );
    }

    /**
     * @Given :count social unlink requests have been sent within 1 minute
     */
    public function socialUnlinkRequestsHaveBeenSent(int $count): void
    {
        $this->rateLimiterTestHelper->consume(
            $this->socialUnlinkLimiter,
            $this->rateLimiterTestHelper->buildUserKey($this->currentUserId()),
            $count
        );
    }

    /**
     * @Then I store the OAuth state from the authorization URL as :key
     */
    public function iStoreTheOAuthStateFromTheAuthorizationUrlAs(string $key): void
    {
        $body = $this->decodeRestResponse();
        Assert::assertIsString($body['authorization_url'] ?? null);
        parse_str((string) parse_url($body['authorization_url'], PHP_URL_QUERY), $query);
        Assert::assertIsString($query['state'] ?? null);

        $this->state->{$key} = $query['state'];
    }

    /**
     * @Then the response should redirect to the frontend with social link result :result
     */
    public function theResponseShouldRedirectToTheFrontendWithResult(string $result): void
    {
        $response = $this->requireResponse();
        Assert::assertSame(Response::HTTP_FOUND, $response->getStatusCode());
        $location = $response->headers->get('Location');
        Assert::assertIsString($location);
        Assert::assertStringStartsWith('http://localhost:3000/settings/social-networks?', $location);
        parse_str((string) parse_url($location, PHP_URL_QUERY), $query);
        Assert::assertSame($result, $query['social_link'] ?? null);
        Assert::assertSame('github', $query['provider'] ?? null);
    }

    /**
     * @Then the response should not carry any token or session cookie
     */
    public function theResponseShouldNotCarryAnyTokenOrSessionCookie(): void
    {
        $response = $this->requireResponse();
        Assert::assertSame([], $response->headers->getCookies());
        $content = (string) $response->getContent();
        Assert::assertStringNotContainsString('access_token', $content);
        Assert::assertStringNotContainsString('refresh_token', $content);
        Assert::assertStringNotContainsString('pending_session_id', $content);
    }

    /**
     * @Then user :email should have a linked :provider identity
     */
    public function userShouldHaveALinkedIdentity(string $email, string $provider): void
    {
        $identity = $this->findIdentity($email, $provider);
        Assert::assertNotNull($identity, sprintf('%s should have a %s identity.', $email, $provider));
    }

    /**
     * @Then user :email should not have a linked :provider identity
     */
    public function userShouldNotHaveALinkedIdentity(string $email, string $provider): void
    {
        Assert::assertNull($this->findIdentity($email, $provider));
    }

    /**
     * @Then user :email should have :count linked social identities
     */
    public function userShouldHaveLinkedSocialIdentities(string $email, int $count): void
    {
        Assert::assertCount($count, $this->identities->findByUserId($this->requireUser($email)->getId()));
    }

    /**
     * @Then the :provider account :code should belong to user :email
     */
    public function theProviderAccountShouldBelongToUser(
        string $provider,
        string $code,
        string $email,
    ): void {
        $identity = $this->identities->findByProviderAndProviderId(
            OAuthProvider::fromString($provider),
            DeterministicOAuthProvider::providerIdFor($provider, $code),
        );

        Assert::assertNotNull($identity);
        Assert::assertSame($this->requireUser($email)->getId(), $identity->getUserId());
    }

    /**
     * @Then no user should exist with email :email
     */
    public function noUserShouldExistWithEmail(string $email): void
    {
        Assert::assertNull($this->users->findByEmail($email));
    }

    /**
     * @Then a social identity linked event should have been published for user :email and provider :provider
     */
    public function aLinkedEventShouldHaveBeenPublished(string $email, string $provider): void
    {
        Assert::assertSame(
            [['userId' => $this->requireUser($email)->getId(), 'provider' => $provider]],
            $this->publisher->linkedEvents()
        );
    }

    /**
     * @Then no social identity linked event should have been published
     */
    public function noLinkedEventShouldHaveBeenPublished(): void
    {
        Assert::assertSame([], $this->publisher->linkedEvents());
    }

    /**
     * @Then a social identity unlinked event should have been published for user :email and provider :provider
     */
    public function anUnlinkedEventShouldHaveBeenPublished(string $email, string $provider): void
    {
        $events = $this->publisher->unlinkedEvents();
        Assert::assertCount(1, $events);
        Assert::assertSame($this->requireUser($email)->getId(), $events[0]['userId']);
        Assert::assertSame($provider, $events[0]['provider']);
    }

    /**
     * @Then no social identity unlinked event should have been published
     */
    public function noUnlinkedEventShouldHaveBeenPublished(): void
    {
        Assert::assertSame([], $this->publisher->unlinkedEvents());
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
     * @When I unlink the :provider social identity through GraphQL
     */
    public function iUnlinkTheSocialIdentity(string $provider): void
    {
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
        Assert::assertStringNotContainsString($text, (string) $this->requireResponse()->getContent());
    }

    /**
     * @return list<array<string, string>>
     */
    private function extractNodes(): array
    {
        $body = $this->decodeRestResponse();
        Assert::assertArrayNotHasKey('errors', $body, (string) $this->requireResponse()->getContent());
        $edges = $body['data']['socialIdentities']['edges'] ?? null;
        Assert::assertIsArray($edges);

        return array_map(static fn (array $edge): array => $edge['node'], $edges);
    }

    /**
     * @return array<string, mixed>
     */
    private function decodeRestResponse(): array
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

    private function findIdentity(string $email, string $provider): ?SocialIdentity
    {
        return $this->identities->findByUserIdAndProvider(
            $this->requireUser($email)->getId(),
            OAuthProvider::fromString($provider),
        );
    }

    private function currentUserId(): string
    {
        $email = $this->state->currentUserEmail;
        Assert::assertIsString($email);

        return $this->requireUser($email)->getId();
    }

    private function requireUser(string $email): User
    {
        $user = $this->users->findByEmail($email);
        Assert::assertInstanceOf(User::class, $user, sprintf('User %s was not found.', $email));

        return $user;
    }
}
