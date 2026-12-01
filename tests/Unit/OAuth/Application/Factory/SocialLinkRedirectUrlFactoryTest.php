<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Factory;

use App\OAuth\Application\Factory\SocialLinkRedirectUrlFactory;
use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Tests\Unit\UnitTestCase;
use InvalidArgumentException;
use PHPUnit\Framework\Attributes\DataProvider;

final class SocialLinkRedirectUrlFactoryTest extends UnitTestCase
{
    public function testCreateBuildsFrontendUrlWithResultAndProvider(): void
    {
        $factory = new SocialLinkRedirectUrlFactory(
            new FrontendUrlFactory('https://app.example.test/'),
            '/settings/social-networks',
        );

        $this->assertSame(
            'https://app.example.test/settings/social-networks?social_link=linked&provider=github',
            $factory->create('github', 'linked')
        );
    }

    public function testCreateEncodesTheResultCode(): void
    {
        $factory = new SocialLinkRedirectUrlFactory(
            new FrontendUrlFactory('https://app.example.test'),
            '/settings',
        );

        $this->assertSame(
            'https://app.example.test/settings?social_link=a%26b&provider=github',
            $factory->create('github', 'a&b')
        );
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function invalidPathProvider(): iterable
    {
        yield 'empty' => [''];
        yield 'relative' => ['settings'];
        yield 'protocol relative' => ['//settings'];
        yield 'with query' => ['/settings?x=1'];
        yield 'with fragment' => ['/settings#x'];
        yield 'with whitespace' => ['/set tings'];
        yield 'trailing newline' => ["/settings\n"];
    }

    #[DataProvider('invalidPathProvider')]
    public function testRejectsInvalidRedirectPaths(string $path): void
    {
        $this->expectException(InvalidArgumentException::class);

        new SocialLinkRedirectUrlFactory(
            new FrontendUrlFactory('https://app.example.test'),
            $path,
        );
    }
}
