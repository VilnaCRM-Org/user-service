<?php

declare(strict_types=1);

namespace App\Tests\Integration\Auth;

use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Infrastructure\Provider\DeterministicOAuthProvider;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Integration\IntegrationTestCase;
use App\Tests\Shared\OAuth\Support\RecordingOAuthPublisher;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\UserFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\HttpKernelInterface;

final class OAuthSocialLinkingIntegrationTest extends IntegrationTestCase
{
    private const FLOW_COOKIE_NAME = 'oauth_flow_binding';

    private HttpKernelInterface $httpKernel;
    private UserRepositoryInterface $userRepository;
    private SocialIdentityRepositoryInterface $identities;
    private RecordingOAuthPublisher $publisher;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $kernel = $this->container->get('kernel');
        $this->assertInstanceOf(HttpKernelInterface::class, $kernel);
        $this->httpKernel = $kernel;
        $this->userRepository = $this->container->get(UserRepositoryInterface::class);
        $this->identities = $this->container->get(SocialIdentityRepositoryInterface::class);
        $this->publisher = $this->container->get(RecordingOAuthPublisher::class);
        $this->publisher->reset();
    }

    public function testLinkingBindsTheProviderAccountToTheStartingUserWithoutTokens(): void
    {
        $user = $this->createUser($this->faker->safeEmail());
        $flow = $this->startLink($user, 'github');

        $callback = $this->completeLink('github', 'integration-link', $flow);

        $this->assertSame(Response::HTTP_FOUND, $callback->getStatusCode());
        $this->assertStringContainsString(
            'social_link=linked&provider=github',
            (string) $callback->headers->get('Location')
        );
        $this->assertSame([], $callback->headers->getCookies());
        $this->assertStringNotContainsString('access_token', (string) $callback->getContent());
        $this->assertGithubIdentityLinked($user, 'integration-link');
    }

    public function testLinkingAProviderAccountOfAnotherUserChangesNothing(): void
    {
        $owner = $this->createUser($this->faker->safeEmail());
        $this->completeLink('github', 'integration-taken', $this->startLink($owner, 'github'));
        $intruder = $this->createUser($this->faker->safeEmail());

        $callback = $this->completeLink(
            'github',
            'integration-taken',
            $this->startLink($intruder, 'github')
        );

        $this->assertStringContainsString(
            'social_link=provider_account_already_linked',
            (string) $callback->headers->get('Location')
        );
        $this->assertNull($this->identities->findByUserIdAndProvider(
            $intruder->getId(),
            OAuthProvider::fromString('github'),
        ));
        $this->assertCount(1, $this->publisher->linkedEvents());
    }

    public function testTheFlowCookieOfAnotherBrowserIsRejected(): void
    {
        $user = $this->createUser($this->faker->safeEmail());
        $flow = $this->startLink($user, 'github');
        $flow['cookie'] = 'another-browsers-binding';

        $callback = $this->completeLink('github', 'integration-csrf', $flow);

        $this->assertSame(Response::HTTP_UNPROCESSABLE_ENTITY, $callback->getStatusCode());
        $this->assertNull($this->identities->findByUserIdAndProvider(
            $user->getId(),
            OAuthProvider::fromString('github'),
        ));
    }

    public function testStartingALinkWithoutATokenIsRejected(): void
    {
        $response = $this->httpKernel->handle(Request::create(
            '/api/social-identities/github/link',
            'POST',
            [],
            [],
            [],
            ['HTTP_ACCEPT' => 'application/json', 'REMOTE_ADDR' => $this->faker->ipv4()],
        ));

        $this->assertSame(Response::HTTP_UNAUTHORIZED, $response->getStatusCode());
    }

    private function assertGithubIdentityLinked(User $user, string $providerAccount): void
    {
        $identity = $this->identities->findByUserIdAndProvider(
            $user->getId(),
            OAuthProvider::fromString('github'),
        );
        $this->assertNotNull($identity);
        $this->assertSame(
            DeterministicOAuthProvider::providerIdFor('github', $providerAccount),
            $identity->getProviderId()
        );
        $events = $this->publisher->linkedEvents();
        $this->assertCount(1, $events);
        $this->assertSame($user->getId(), $events[0]['userId']);
        $this->assertSame('github', $events[0]['provider']);
        $this->assertNotSame('', $events[0]['sessionId']);
    }

    /**
     * @return array{state: string, cookie: string}
     */
    private function startLink(User $user, string $provider): array
    {
        $response = $this->httpKernel->handle(Request::create(
            sprintf('/api/social-identities/%s/link', $provider),
            'POST',
            [],
            [],
            [],
            $this->createAuthenticatedHeaders($user->getId())
            + ['REMOTE_ADDR' => $this->faker->ipv4()],
        ));

        $this->assertSame(Response::HTTP_OK, $response->getStatusCode());
        $body = json_decode((string) $response->getContent(), true, 512, JSON_THROW_ON_ERROR);
        parse_str((string) parse_url($body['authorization_url'], PHP_URL_QUERY), $query);
        $cookie = null;
        foreach ($response->headers->getCookies() as $candidate) {
            if ($candidate->getName() === self::FLOW_COOKIE_NAME) {
                $cookie = $candidate->getValue();
            }
        }
        $this->assertIsString($cookie);

        return ['state' => (string) $query['state'], 'cookie' => $cookie];
    }

    /**
     * @param array{state: string, cookie: string} $flow
     */
    private function completeLink(string $provider, string $code, array $flow): Response
    {
        return $this->httpKernel->handle(Request::create(
            sprintf(
                '/api/auth/social/%s/callback?%s',
                $provider,
                http_build_query(['code' => $code, 'state' => $flow['state']]),
            ),
            'GET',
            [],
            [self::FLOW_COOKIE_NAME => $flow['cookie']],
            [],
            ['HTTP_ACCEPT' => 'application/json', 'REMOTE_ADDR' => $this->faker->ipv4()],
        ));
    }

    private function createUser(string $email): User
    {
        $user = $this->container->get(UserFactoryInterface::class)->create(
            $email,
            $this->faker->lexify('??'),
            sprintf('%sAa1!', $this->faker->regexify('[A-Za-z0-9]{12}')),
            $this->container->get(UuidTransformer::class)
                ->transformFromString($this->faker->uuid()),
        );
        $this->assertInstanceOf(User::class, $user);
        $user->setConfirmed(true);
        $this->userRepository->save($user);

        return $user;
    }
}
