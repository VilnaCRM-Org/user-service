<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Exception;

use App\OAuth\Domain\Exception\UnconfirmedAccountLinkException;
use App\Tests\Unit\UnitTestCase;

final class UnconfirmedAccountLinkExceptionTest extends UnitTestCase
{
    public function testMessageDescribesTheRefusal(): void
    {
        $exception = new UnconfirmedAccountLinkException();

        $this->assertSame(
            'Refusing to link a social identity to an unconfirmed local account',
            $exception->getMessage()
        );
    }
}
