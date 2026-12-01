<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

interface AvatarKeyFactoryInterface
{
    public function create(): string;
}
