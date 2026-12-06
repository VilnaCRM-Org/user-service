<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\PasskeyConfigurationFactory;
use App\User\Application\Transformer\PasskeyAllowedOriginTransformer;
use App\User\Application\Validator\PasskeyRpIdValidator;
use InvalidArgumentException;

use function sprintf;
use function sys_get_temp_dir;

final class PasskeyConfigurationFactoryProductionTest extends UnitTestCase
{
    public function testProductionAllowsHttpsOriginForRpIdSubdomain(): void
    {
        $rpId = $this->faker->domainName();
        $origin = sprintf('https://app.%s', $rpId);
        $configuration = $this->factory()->create(
            $rpId,
            $this->faker->company(),
            $origin,
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );

        self::assertSame([$origin], $configuration->getAllowedOrigins());
    }

    public function testProductionRejectsHttpOrigin(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('Production passkey allowed origins must use HTTPS.');

        $this->factory()->create(
            'example.com',
            $this->faker->company(),
            'http://example.com',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    public function testProductionRejectsOriginOutsideRpId(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage(
            'Production passkey allowed origin host must match the relying party ID or subdomain.'
        );

        $this->factory()->create(
            'example.com',
            $this->faker->company(),
            'https://example.net',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    public function testProductionRejectsLocalhostRpId(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage(
            'Production passkey relying party ID must be a public host name.'
        );

        $this->factory()->create(
            'localhost',
            $this->faker->company(),
            'https://localhost',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    public function testProductionRejectsSingleLabelRpId(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage(
            'Production passkey relying party ID must be a public host name.'
        );

        $this->factory()->create(
            'intranet',
            $this->faker->company(),
            'https://intranet',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    public function testProductionRejectsKnownPublicSuffixRpId(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage(
            'Production passkey relying party ID must be a public host name.'
        );

        $this->factory()->create(
            'co.uk',
            $this->faker->company(),
            'https://example.co.uk',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    public function testProductionRejectsPublicSuffixRpIdWithTrailingDot(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('Passkey relying party ID must be a host name.');

        $this->factory()->create(
            'co.uk.',
            $this->faker->company(),
            'https://co.uk.',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    public function testProductionRejectsPublicSuffixRpIdFromPublicSuffixList(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage(
            'Production passkey relying party ID must be a public host name.'
        );

        $this->factory()->create(
            'ac.ae',
            $this->faker->company(),
            'https://example.ac.ae',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    public function testProductionRejectsIdnPublicSuffixRpIdInPunycodeForm(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage(
            'Production passkey relying party ID must be a public host name.'
        );

        $this->factory()->create(
            'xn--55qx5d.cn',
            $this->faker->company(),
            'https://example.xn--55qx5d.cn',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    public function testProductionRejectsHongKongIdnPublicSuffixRpIdInPunycodeForm(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage(
            'Production passkey relying party ID must be a public host name.'
        );

        $this->factory()->create(
            'xn--55qx5d.hk',
            $this->faker->company(),
            'https://example.xn--55qx5d.hk',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    public function testProductionRejectsWildcardPublicSuffixRpIdFromPublicSuffixList(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage(
            'Production passkey relying party ID must be a public host name.'
        );

        $this->factory()->create(
            'example.ck',
            $this->faker->company(),
            'https://app.example.ck',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    public function testProductionAllowsPublicSuffixExceptionRpId(): void
    {
        $configuration = $this->factory()->create(
            'www.ck',
            $this->faker->company(),
            'https://login.www.ck',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );

        self::assertSame('www.ck', $configuration->getRpId());
        self::assertSame(['https://login.www.ck'], $configuration->getAllowedOrigins());
    }

    public function testProductionRejectsRpIdWhenPublicSuffixListCannotBeRead(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage(
            'Production passkey relying party ID must be a public host name.'
        );

        $this->factory()->create(
            'example.com',
            $this->faker->company(),
            'https://example.com',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod',
            sprintf('%s/%s.dat', sys_get_temp_dir(), $this->faker->uuid())
        );
    }

    public function testProductionAllowsRegistrableDomainBelowKnownPublicSuffix(): void
    {
        $configuration = $this->factory()->create(
            'example.co.uk',
            $this->faker->company(),
            'https://app.example.co.uk',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );

        self::assertSame('example.co.uk', $configuration->getRpId());
        self::assertSame(['https://app.example.co.uk'], $configuration->getAllowedOrigins());
    }

    public function testProductionAllowsRegistrableDomainBelowIdnPublicSuffix(): void
    {
        $configuration = $this->factory()->create(
            'example.xn--55qx5d.cn',
            $this->faker->company(),
            'https://login.example.xn--55qx5d.cn',
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );

        self::assertSame('example.xn--55qx5d.cn', $configuration->getRpId());
        self::assertSame(
            ['https://login.example.xn--55qx5d.cn'],
            $configuration->getAllowedOrigins()
        );
    }

    /**
     * @dataProvider malformedProductionOriginProvider
     */
    public function testProductionRejectsMalformedSubdomainOrigin(string $origin): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('Passkey allowed origin must be a browser origin.');

        $this->factory()->create(
            'example.com',
            $this->faker->company(),
            $origin,
            $this->faker->numberBetween(60, 600),
            $this->faker->numberBetween(60, 600),
            'prod'
        );
    }

    /**
     * @return iterable<string, array{origin: string}>
     */
    public static function malformedProductionOriginProvider(): iterable
    {
        yield 'space in label' => ['origin' => 'https://evil .example.com'];
        yield 'empty label' => ['origin' => 'https://evil..example.com'];
        yield 'leading hyphen' => ['origin' => 'https://-evil.example.com'];
        yield 'trailing hyphen' => ['origin' => 'https://evil-.example.com'];
    }

    private function factory(): PasskeyConfigurationFactory
    {
        return new PasskeyConfigurationFactory(
            new PasskeyAllowedOriginTransformer(),
            new PasskeyRpIdValidator()
        );
    }
}
