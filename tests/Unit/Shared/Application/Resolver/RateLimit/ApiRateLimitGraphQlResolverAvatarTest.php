<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

final class ApiRateLimitGraphQlResolverAvatarTest extends ApiRateLimitGraphQlResolverTestCase
{
    private const MUTATION = 'mutation { removeAvatarUser(input: {id: "x"}) { user { id } } }';

    public function testRemoveAvatarMutationIsThrottledPerAuthenticatedUser(): void
    {
        $userId = $this->faker->uuid();
        $this->jwtConverter->method('decode')
            ->willReturn($this->buildValidPayload(['sub' => $userId]));
        $request = $this->createGraphQlMutationRequest(self::MUTATION);
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        $resolver = $this->createGraphQlResolver(
            $this->createClientIdentityResolver($this->jwtConverter)
        );
        $byName = array_column($resolver->resolve($request), 'key', 'name');

        self::assertSame('user:' . $userId, $byName['user_avatar']);
    }

    public function testRemoveAvatarMutationWithoutAuthenticationHasNoUserBucket(): void
    {
        $request = $this->createGraphQlMutationRequest(self::MUTATION);

        $names = array_column($this->createGraphQlResolver()->resolve($request), 'name');

        self::assertNotContains('user_avatar', $names);
    }
}
