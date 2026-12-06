<?php

declare(strict_types=1);

namespace App\Tests\Behat\OAuthContext;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Infrastructure\Provider\DeterministicOAuthProvider;
use App\Tests\Behat\UserContext\DocumentManagerResetter;
use App\Tests\Behat\UserContext\UserOperationsState;
use App\Tests\Shared\OAuth\Support\RecordingOAuthPublisher;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\UserRepositoryInterface;
use Behat\Behat\Context\Context;
use DateTimeImmutable;
use PHPUnit\Framework\Assert;
use Symfony\Component\HttpFoundation\Response;

/**
 * Steps for linking, listing and unlinking social sign-in providers.
 */
final readonly class SocialIdentityContext implements Context
{
    public function __construct(
        private UserOperationsState $state,
        private SocialIdentityRepositoryInterface $identities,
        private UserRepositoryInterface $users,
        private IdFactoryInterface $idFactory,
        private RecordingOAuthPublisher $publisher,
        private DocumentManagerResetter $documentManagerResetter,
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
        // A cached user is detached from the document manager, so saving it persists nothing.
        $this->documentManagerResetter->clear();
        $user = $this->requireUser($email);
        $user->setHasPassword(false);
        $this->users->save($user);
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
     * @Then /^the response should redirect to the frontend with social link result "([^"]+)"(?: for provider "([^"]+)")?$/
     */
    public function theResponseShouldRedirectToTheFrontendWithResult(
        string $result,
        string $provider = 'github'
    ): void {
        $response = $this->requireResponse();
        Assert::assertSame(Response::HTTP_FOUND, $response->getStatusCode());
        $location = $response->headers->get('Location');
        Assert::assertIsString($location);
        Assert::assertStringStartsWith(
            'http://localhost:3000/settings/social-networks?',
            $location
        );
        parse_str((string) parse_url($location, PHP_URL_QUERY), $query);
        Assert::assertSame(
            ['social_link' => $result, 'provider' => $provider],
            $query,
            'The redirect carries only the result and the provider, never a token.'
        );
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
        $message = sprintf('%s should have a %s identity.', $email, $provider);
        Assert::assertNotNull($identity, $message);
    }

    /**
     * @Then user :email should not have a linked :provider identity
     */
    public function userShouldNotHaveALinkedIdentity(string $email, string $provider): void
    {
        Assert::assertNull($this->findIdentity($email, $provider));
    }

    /**
     * @Then user :email should still be unconfirmed
     */
    public function userShouldStillBeUnconfirmed(string $email): void
    {
        Assert::assertFalse($this->requireUser($email)->isConfirmed());
    }

    /**
     * @Then user :email should have :count linked social identities
     */
    public function userShouldHaveLinkedSocialIdentities(string $email, int $count): void
    {
        $userId = $this->requireUser($email)->getId();
        Assert::assertCount($count, $this->identities->findByUserId($userId));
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
        $events = $this->publisher->linkedEvents();
        Assert::assertCount(1, $events);
        Assert::assertSame($this->requireUser($email)->getId(), $events[0]['userId']);
        Assert::assertSame($provider, $events[0]['provider']);
        Assert::assertNotSame('', $events[0]['sessionId']);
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
     * @return array<string, string>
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

    private function requireUser(string $email): User
    {
        $user = $this->users->findByEmail($email);
        Assert::assertInstanceOf(User::class, $user, sprintf('User %s was not found.', $email));

        return $user;
    }
}
