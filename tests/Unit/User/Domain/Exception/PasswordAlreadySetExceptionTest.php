<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Exception;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\PasswordAlreadySetException;

final class PasswordAlreadySetExceptionTest extends UnitTestCase
{
    public function testExceptionMessage(): void
    {
        $exception = new PasswordAlreadySetException();

        $this->assertSame('Password is already set', $exception->getMessage());
    }

    public function testExceptionCode(): void
    {
        $exception = new PasswordAlreadySetException();

        $this->assertSame(0, $exception->getCode());
    }

    public function testGetErrorCode(): void
    {
        $exception = new PasswordAlreadySetException();

        $this->assertSame('PASSWORD_ALREADY_SET', $exception->getErrorCode());
    }

    public function testGetTranslationTemplate(): void
    {
        $exception = new PasswordAlreadySetException();

        $this->assertSame(
            'error.password-already-set',
            $exception->getTranslationTemplate()
        );
    }
}
