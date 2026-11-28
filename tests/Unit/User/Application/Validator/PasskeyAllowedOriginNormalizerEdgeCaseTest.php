<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Validator;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Validator\PasskeyAllowedOriginNormalizer;
use InvalidArgumentException;

final class PasskeyAllowedOriginNormalizerEdgeCaseTest extends UnitTestCase
{
    /**
     * @dataProvider partiallyParsedOriginProvider
     */
    public function testRejectsOriginsMissingEitherSchemeOrHost(string $origin): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('Passkey allowed origin must be a browser origin.');

        (new PasskeyAllowedOriginNormalizer())->normalize($origin, 'dev', 'example.com');
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function partiallyParsedOriginProvider(): iterable
    {
        yield 'host without scheme' => ['//example.com'];
        yield 'scheme without host' => ['https:example'];
    }

    /**
     * @dataProvider unbalancedBracketHostProvider
     */
    public function testRejectsHostsWithOnlyOneIpv6Bracket(string $origin): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('Passkey allowed origin must be a browser origin.');

        (new PasskeyAllowedOriginNormalizer())->normalize($origin, 'dev', 'example.com');
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function unbalancedBracketHostProvider(): iterable
    {
        yield 'closing bracket only' => ['https://ab.example.com]'];
        yield 'opening bracket only' => ['https://[ab.example.com'];
    }

    public function testKeepsExplicitPortAndOmitsMissingPort(): void
    {
        $normalizer = new PasskeyAllowedOriginNormalizer();

        self::assertSame(
            'https://app.example.com:8443',
            $normalizer->normalize('https://app.example.com:8443', 'dev', 'example.com')
        );
        self::assertSame(
            'https://app.example.com',
            $normalizer->normalize('https://app.example.com', 'dev', 'example.com')
        );
    }

    public function testAcceptsNonLocalhostIpv6HostOutsideProduction(): void
    {
        self::assertSame(
            'https://[2001:db8::1]:8443',
            (new PasskeyAllowedOriginNormalizer())->normalize(
                'https://[2001:db8::1]:8443',
                'dev',
                'example.com'
            )
        );
    }

    public function testProductionMatchesUppercaseRpIdCaseInsensitively(): void
    {
        $normalizer = new PasskeyAllowedOriginNormalizer();

        self::assertSame(
            'https://example.com',
            $normalizer->normalize('https://example.com', 'prod', 'EXAMPLE.COM')
        );
        self::assertSame(
            'https://app.example.com',
            $normalizer->normalize('https://app.example.com', 'prod', 'EXAMPLE.COM')
        );
    }

    public function testProductionRejectsHostThatOnlySharesTheRpIdSuffixWithoutDot(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('must match the relying party ID');

        (new PasskeyAllowedOriginNormalizer())->normalize(
            'https://badexample.com',
            'prod',
            'example.com'
        );
    }
}
