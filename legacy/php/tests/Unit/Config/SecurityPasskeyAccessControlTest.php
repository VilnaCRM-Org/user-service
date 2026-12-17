<?php

declare(strict_types=1);

namespace App\Tests\Unit\Config;

use App\Tests\Unit\UnitTestCase;
use Symfony\Component\Yaml\Yaml;

final class SecurityPasskeyAccessControlTest extends UnitTestCase
{
    /**
     * @dataProvider publicPathProvider
     */
    public function testExactPublicPasskeyEndpointsMatch(string $path): void
    {
        self::assertSame(1, preg_match($this->publicPasskeyPattern(), $path));
    }

    /**
     * @dataProvider protectedPathProvider
     */
    public function testOtherPasskeyPathsAreNotPublic(string $path): void
    {
        self::assertSame(0, preg_match($this->publicPasskeyPattern(), $path));
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function publicPathProvider(): iterable
    {
        yield 'signup options' => ['/api/passkeys/signup/options'];
        yield 'signup complete' => ['/api/passkeys/signup/complete'];
        yield 'signin options' => ['/api/passkeys/signin/options'];
        yield 'signin complete' => ['/api/passkeys/signin/complete'];
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function protectedPathProvider(): iterable
    {
        yield 'register options' => ['/api/passkeys/register/options'];
        yield 'signup extra segment' => ['/api/passkeys/signup/options/extra'];
        yield 'signin unknown action' => ['/api/passkeys/signin/delete'];
        yield 'signup bare' => ['/api/passkeys/signup'];
        yield 'signin prefix only' => ['/api/passkeys/signinx/options'];
    }

    private function publicPasskeyPattern(): string
    {
        $config = Yaml::parseFile(dirname(__DIR__, 3) . '/config/packages/security.yaml');

        foreach ($config['security']['access_control'] as $rule) {
            if (str_contains($rule['path'], 'passkeys')) {
                return '#' . $rule['path'] . '#';
            }
        }

        self::fail('Public passkey access rule not found.');
    }
}
