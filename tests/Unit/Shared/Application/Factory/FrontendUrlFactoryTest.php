<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Factory;

use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Tests\Unit\UnitTestCase;

final class FrontendUrlFactoryTest extends UnitTestCase
{
    public function testCreateAppendsPathAndEncodedQuery(): void
    {
        $factory = new FrontendUrlFactory('https://app.example.com');

        self::assertSame(
            'https://app.example.com/password-reset?token=a%2Bb%2Fc%3D+d',
            $factory->create('/password-reset', ['token' => 'a+b/c= d'])
        );
    }

    public function testCreateWithoutQueryReturnsBareUrl(): void
    {
        $factory = new FrontendUrlFactory('http://localhost:3000');

        self::assertSame(
            'http://localhost:3000/confirm-email',
            $factory->create('/confirm-email')
        );
    }

    public function testPortIsAllowed(): void
    {
        $factory = new FrontendUrlFactory('https://app.example.com:8443');

        self::assertSame('https://app.example.com:8443/x', $factory->create('/x'));
    }

    public function testTrailingSlashAndWhitespaceAreIgnored(): void
    {
        $factory = new FrontendUrlFactory(" https://app.example.com/ \n");

        self::assertSame(
            'https://app.example.com/x?token=t',
            $factory->create('/x', ['token' => 't'])
        );
    }

    /**
     * @dataProvider invalidBaseUrlProvider
     */
    public function testInvalidBaseUrlFailsWiring(string $baseUrl): void
    {
        $this->expectException(\InvalidArgumentException::class);
        $this->expectExceptionMessage('FRONTEND_BASE_URL');

        new FrontendUrlFactory($baseUrl);
    }

    /**
     * @return array<string, array{string}>
     */
    public static function invalidBaseUrlProvider(): array
    {
        return [
            'empty' => [''],
            'blank' => ['   '],
            'only slash' => ['/'],
            'relative' => ['/app'],
            'protocol relative' => ['//app.example.com'],
            'no scheme' => ['app.example.com'],
            'other scheme' => ['ftp://app.example.com'],
            'scheme only' => ['https://'],
            'no host' => ['https:'],
            'with path' => ['https://app.example.com/app'],
            'inner whitespace' => ['https://app example.com'],
            'empty fragment' => ['https://a.com#'],
            'query' => ['https://a.com?x=1'],
            'empty query' => ['https://a.com?'],
            'userinfo' => ['https://u:p@evil.com'],
            'backslash' => ['https://a.com\\evil'],
            'no host with port' => ['https://:80'],
        ];
    }
}
