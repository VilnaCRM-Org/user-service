<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\ApiRateLimitOAuthSocialTargetResolver;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitPathResolver;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitOAuthSocialTargetResolverTest extends UnitTestCase
{
    /**
     * @dataProvider limitedMethodProvider
     */
    public function testInitiateIsLimitedForGetAndHead(string $method): void
    {
        $clientIp = $this->faker->ipv4();

        self::assertSame(
            ['name' => 'oauth_social_initiate', 'key' => 'ip:' . $clientIp],
            $this->resolve('/api/auth/social/github', $method, $clientIp)
        );
    }

    /**
     * @dataProvider limitedMethodProvider
     */
    public function testCallbackIsLimitedForGetAndHead(string $method): void
    {
        $clientIp = $this->faker->ipv4();

        self::assertSame(
            ['name' => 'oauth_social_callback', 'key' => 'ip:' . $clientIp],
            $this->resolve('/api/auth/social/github/callback', $method, $clientIp)
        );
    }

    /**
     * @dataProvider unlimitedMethodProvider
     */
    public function testOtherMethodsAreNotLimited(string $method): void
    {
        self::assertNull($this->resolve('/api/auth/social/github', $method, $this->faker->ipv4()));
        self::assertNull(
            $this->resolve('/api/auth/social/github/callback', $method, $this->faker->ipv4())
        );
    }

    public function testEncodedPathsAreLimitedLikeDecodedPaths(): void
    {
        $clientIp = $this->faker->ipv4();

        self::assertSame(
            ['name' => 'oauth_social_initiate', 'key' => 'ip:' . $clientIp],
            $this->resolve('/%61pi/auth/s%6Fcial/github', 'GET', $clientIp)
        );
        self::assertSame(
            ['name' => 'oauth_social_callback', 'key' => 'ip:' . $clientIp],
            $this->resolve('/api/auth/social/github/c%61llback', 'GET', $clientIp)
        );
    }

    public function testUnrelatedPathIsNotLimitedForHead(): void
    {
        self::assertNull($this->resolve('/api/users', 'HEAD', $this->faker->ipv4()));
    }

    /**
     * @return array<string, array{string}>
     */
    public static function limitedMethodProvider(): array
    {
        return ['GET' => ['GET'], 'HEAD' => ['HEAD']];
    }

    /**
     * @return array<string, array{string}>
     */
    public static function unlimitedMethodProvider(): array
    {
        return ['POST' => ['POST'], 'PUT' => ['PUT'], 'DELETE' => ['DELETE']];
    }

    /**
     * @return array{name: string, key: string}|null
     */
    private function resolve(string $path, string $method, string $clientIp): ?array
    {
        return (new ApiRateLimitOAuthSocialTargetResolver(new ApiRateLimitPathResolver()))->resolve(
            Request::create($path, $method, [], [], [], ['REMOTE_ADDR' => $clientIp])
        );
    }
}
