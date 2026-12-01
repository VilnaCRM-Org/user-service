<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Factory;

use App\OAuth\Application\Factory\OAuthProviderFactory;
use App\Tests\Unit\UnitTestCase;
use InvalidArgumentException;

final class OAuthProviderFactoryTest extends UnitTestCase
{
    public function testCreateTrimsAndLowercasesTheName(): void
    {
        $provider = (new OAuthProviderFactory())->create("  GitHub \n");

        $this->assertSame('github', $provider->value);
    }

    public function testCreateRejectsABlankName(): void
    {
        $this->expectException(InvalidArgumentException::class);

        (new OAuthProviderFactory())->create('   ');
    }
}
