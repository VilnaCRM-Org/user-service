<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use PHPUnit\Framework\Attributes\DataProvider;
use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitRequestResolverAvatarLimitersTest extends
    ApiRateLimitRequestResolverTestCase
{
    #[DataProvider('avatarMethods')]
    public function testAvatarWritesAreThrottledPerAuthenticatedUser(string $method): void
    {
        $subject = $this->faker->uuid();
        $this->jwtConverter->method('decode')
            ->willReturn($this->buildValidPayload(['sub' => $subject]));
        $request = Request::create('/api/users/' . $this->faker->uuid() . '/avatar', $method);
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        $resolver = $this->createRequestResolver($this->jwtConverter);
        $limiters = $resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertSame('user:' . $subject, $byName['user_avatar']);
        self::assertArrayNotHasKey('user_update', $byName);
        self::assertArrayNotHasKey('user_delete', $byName);
    }

    /**
     * @return array<string, array{string}>
     */
    public static function avatarMethods(): array
    {
        return ['upload' => ['POST'], 'removal' => ['DELETE']];
    }

    public function testUnauthenticatedAvatarWritesHaveNoUserBucket(): void
    {
        $request = Request::create('/api/users/' . $this->faker->uuid() . '/avatar', 'POST');

        $limiters = $this->createRequestResolver()->resolveEndpointLimiters($request);

        self::assertNotContains('user_avatar', array_column($limiters, 'name'));
    }

    public function testReadingTheAvatarPathIsNotThrottledByTheUserBucket(): void
    {
        $request = Request::create('/api/users/' . $this->faker->uuid() . '/avatar', 'GET');

        $limiters = $this->createRequestResolver()->resolveEndpointLimiters($request);

        self::assertNotContains('user_avatar', array_column($limiters, 'name'));
    }

    public function testOtherUserSubPathsAreNotThrottledByTheUserBucket(): void
    {
        $request = Request::create('/api/users/' . $this->faker->uuid() . '/avatar/extra', 'POST');

        $limiters = $this->createRequestResolver()->resolveEndpointLimiters($request);

        self::assertNotContains('user_avatar', array_column($limiters, 'name'));
    }

    #[DataProvider('encodedAvatarPaths')]
    public function testEncodedAvatarPathsAreThrottledLikeDecodedPaths(string $path): void
    {
        $subject = $this->faker->uuid();
        $this->jwtConverter->method('decode')
            ->willReturn($this->buildValidPayload(['sub' => $subject]));
        $request = Request::create($path, 'POST');
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        $limiters = $this->createRequestResolver($this->jwtConverter)
            ->resolveEndpointLimiters($request);

        self::assertSame('user:' . $subject, array_column($limiters, 'key', 'name')['user_avatar']);
    }

    /**
     * @return array<string, array{string}>
     */
    public static function encodedAvatarPaths(): array
    {
        return [
            'encoded segment' => ['/api/users/abc/%61vatar'],
            'encoded prefix' => ['/%61pi/users/abc/avatar'],
            'encoded users' => ['/api/%75sers/abc/avatar'],
        ];
    }
}
