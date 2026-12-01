<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Converter\JwtTokenConverterInterface;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitRequestResolver;
use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitSocialIdentityLimitersTest extends RateLimitClientTestCase
{
    private const UNLINK_FIELD
        = 'unlinkSocialIdentityUser(input: {provider: "%s"}) { user { success } }';

    public function testStartLinkIsLimitedPerAuthenticatedUser(): void
    {
        $subject = $this->faker->uuid();
        $resolver = $this->createResolverWithAuthenticatedSubject($subject);
        $request = Request::create('/api/social-identities/github/link', 'POST');
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        $limiters = $resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertSame('user:' . $subject, $byName['social_link_start']);
    }

    public function testStartLinkIsNotLimitedByTheUserLimiterWhenUnauthenticated(): void
    {
        $request = Request::create('/api/social-identities/github/link', 'POST');

        $names = array_column(
            $this->createRequestResolver()->resolveEndpointLimiters($request),
            'name'
        );

        self::assertNotContains('social_link_start', $names);
    }

    public function testOnlyPostStartsALink(): void
    {
        $resolver = $this->createResolverWithAuthenticatedSubject($this->faker->uuid());
        $request = Request::create('/api/social-identities/github/link', 'GET');
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        $names = array_column($resolver->resolveEndpointLimiters($request), 'name');

        self::assertNotContains('social_link_start', $names);
    }

    public function testOtherSocialIdentityPathsAreNotLimited(): void
    {
        $resolver = $this->createResolverWithAuthenticatedSubject($this->faker->uuid());

        $paths = ['/api/social-identities/github', '/api/social-identities/github/link/x'];
        foreach ($paths as $path) {
            $request = Request::create($path, 'POST');
            $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

            $names = array_column($resolver->resolveEndpointLimiters($request), 'name');

            self::assertNotContains('social_link_start', $names, $path);
        }
    }

    public function testUnlinkMutationIsLimitedPerAuthenticatedUser(): void
    {
        $userId = $this->faker->uuid();
        $jwtConverter = $this->createMock(JwtTokenConverterInterface::class);
        $jwtConverter->method('decode')->willReturn($this->buildValidPayload(['sub' => $userId]));
        $request = $this->createGraphQlMutationRequest($this->unlinkMutation(['github']));
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        $identityResolver = $this->createClientIdentityResolver($jwtConverter);
        $resolver = $this->createGraphQlResolver($identityResolver);
        $byName = array_column($resolver->resolve($request), 'key', 'name');

        self::assertSame('user:' . $userId, $byName['social_unlink']);
    }

    public function testRepeatedUnlinkMutationsEachConsumeAToken(): void
    {
        $jwtConverter = $this->createMock(JwtTokenConverterInterface::class);
        $jwtConverter->method('decode')->willReturn(
            $this->buildValidPayload(['sub' => $this->faker->uuid()])
        );
        $request = $this->createGraphQlMutationRequest($this->unlinkMutation(['github', 'google']));
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        $identityResolver = $this->createClientIdentityResolver($jwtConverter);
        $resolver = $this->createGraphQlResolver($identityResolver);
        $names = array_column($resolver->resolve($request), 'name');

        self::assertSame(['social_unlink', 'social_unlink'], $names);
    }

    public function testUnlinkMutationIsSkippedWhenUnauthenticated(): void
    {
        $request = $this->createGraphQlMutationRequest($this->unlinkMutation(['github']));

        $names = array_column($this->createGraphQlResolver()->resolve($request), 'name');

        self::assertNotContains('social_unlink', $names);
    }

    private function createResolverWithAuthenticatedSubject(
        string $subject
    ): ApiRateLimitRequestResolver {
        $jwtConverter = $this->createMock(JwtTokenConverterInterface::class);
        $jwtConverter->method('decode')->willReturn(
            $this->buildValidPayload(['sub' => $subject])
        );

        return $this->createRequestResolver($jwtConverter);
    }

    /**
     * @param list<string> $providers
     */
    private function unlinkMutation(array $providers): string
    {
        $fields = [];
        foreach ($providers as $index => $provider) {
            $fields[] = sprintf('f%d: ' . self::UNLINK_FIELD, $index, $provider);
        }

        return 'mutation { ' . implode(' ', $fields) . ' }';
    }
}
